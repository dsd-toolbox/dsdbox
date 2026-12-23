//! Upsampling to DSD64 to DSD1024 with the `dsd-upsample` crate. DSD64 output needs PCM
//! input; DSD input goes to DSD128 and up.

use super::{ensure_dir, stem, Ctx, EngineError, EngineOutput};
use crate::model::{Existing, UpsampleSpec};
use dsd2pcm::wav::{WavFormat, WavWriter};
use dsd_upsample::{convert_file_with, Options, Output};
use std::path::PathBuf;

pub const MULTS: [u32; 5] = [64, 128, 256, 512, 1024];

pub fn output_path(spec: &UpsampleSpec) -> PathBuf {
    spec.out_dir
        .join(format!("{}-DSD{}.{}", stem(&spec.input), spec.mult, spec.container.ext()))
}

/// Files dsd-upsample reads itself.
const NATIVE: [&str; 5] = ["dsf", "dff", "dsd", "wav", "flac"];
/// Files decoded to a temporary WAV first (see `pcm.rs`; AIFF included, WAV and FLAC are in `NATIVE`).
pub const DECODED: [&str; 8] = ["aif", "aiff", "m4a", "mp4", "mp3", "aac", "ogg", "oga"];

fn decode_to_wav(input: &std::path::Path, tmp: &std::path::Path, ctx: &Ctx) -> Result<(), EngineError> {
    let mut writer: Option<WavWriter<std::io::BufWriter<std::fs::File>>> = None;
    let (mut frames, mut bytes) = (0u64, Vec::<u8>::new());
    super::pcm::decode(input, ctx, |b| {
        if writer.is_none() {
            let f = std::fs::File::create(tmp).map_err(EngineError::failed)?;
            writer =
                Some(WavWriter::new(std::io::BufWriter::new(f), WavFormat::I32, b.channels as u16, b.rate).map_err(EngineError::failed)?);
        }
        bytes.clear();
        for x in b.samples {
            bytes.extend_from_slice(&((f64::from(*x) * 2147483648.0).round().clamp(-2147483648.0, 2147483647.0) as i32).to_le_bytes());
        }
        writer.as_mut().unwrap().write_raw(&bytes).map_err(EngineError::failed)?;
        frames += (b.samples.len() / b.channels) as u64;
        if b.total > 0 {
            ctx.progress((frames as f64 / b.total as f64 * 30.0).min(30.0), "Decoding");
        }
        Ok(())
    })?;
    writer
        .ok_or_else(|| EngineError::failed("the file has no audio"))?
        .finish()
        .map_err(EngineError::failed)?;
    Ok(())
}

pub fn run(spec: &UpsampleSpec, ctx: &Ctx) -> Result<EngineOutput, EngineError> {
    let ext = spec
        .input
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    ensure_dir(&spec.out_dir)?;
    let (want, replaces) = match super::resolve(output_path(spec), spec.existing) {
        super::Target::Write(p, r) => (p, r),
        super::Target::Skip => {
            ctx.progress(100.0, "Skipped: the file is already there");
            return Ok(super::one_file_output(None, false, &spec.out_dir, String::new()));
        }
    };
    let mut o = if DECODED.contains(&ext.as_str()) && !NATIVE.contains(&ext.as_str()) {
        let tmp = spec.out_dir.join(format!(".{}.dsdtb-tmp.wav", stem(&spec.input)));
        let r = decode_to_wav(&spec.input, &tmp, ctx);
        let r = r.and_then(|_| {
            let inner = UpsampleSpec {
                input: tmp.clone(),
                existing: Existing::Replace,
                ..spec.clone()
            };
            let tmp_out = output_path(&inner);
            let mut o = run_native(&inner, &tmp_out, ctx, 30.0)?;
            // the output is named after the original file
            std::fs::rename(&tmp_out, &want).map_err(EngineError::failed)?;
            o.outputs[0] = want.clone();
            Ok(o)
        });
        let _ = std::fs::remove_file(&tmp);
        r?
    } else {
        run_native(spec, &want, ctx, 0.0)?
    };
    let out = o.outputs.pop();
    Ok(super::one_file_output(out, replaces, &spec.out_dir, o.detail))
}

fn run_native(spec: &UpsampleSpec, out: &std::path::Path, ctx: &Ctx, base: f64) -> Result<EngineOutput, EngineError> {
    if !MULTS.contains(&spec.mult) {
        return Err(EngineError::failed(format!("unsupported DSD rate DSD{}", spec.mult)));
    }
    let out = out.to_path_buf();
    let opts = Options::new(Output::Dsd { mult: spec.mult });
    opts.validate().map_err(EngineError::failed)?;
    let name = spec.input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    ctx.message(0.0, &format!("Upsampling {name} to DSD{}", spec.mult));
    let mut hook = |done: u64, total: u64| {
        let pct = if total == 0 { 0.0 } else { done as f64 / total as f64 * 100.0 };
        ctx.progress(
            base + pct * (100.0 - base) / 100.0,
            &format!("Upsampling {name} to DSD{}", spec.mult),
        )
    };
    match convert_file_with(&spec.input, &out, &opts, Some(&mut hook)) {
        Ok(r) => {
            ctx.progress(100.0, "Done");
            Ok(EngineOutput {
                outputs: vec![out],
                detail: format!(
                    "{} Hz to {} Hz, {:.1} s, {} samples per channel",
                    r.in_rate, r.out_rate, r.seconds, r.out_samples
                ),
                ..Default::default()
            })
        }
        Err(dsd_upsample::Error::Cancelled) => Err(EngineError::Cancelled),
        Err(e) => Err(EngineError::failed(e)),
    }
}
