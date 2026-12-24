//! Upsampling to DSD64 to DSD1024 with the `dsd-upsample` crate. DSD64 output needs PCM
//! input; DSD input goes to DSD128 and up.

use super::{ensure_dir, stem, Ctx, EngineError, EngineOutput};
use crate::model::{DsdContainer, Existing, LowPass, UpsampleSpec};
use dsd2pcm::wav::{WavFormat, WavWriter};
use dsd_upsample::dsd2pcm::Cutoff;
use dsd_upsample::{convert_file_to, FileOutput, Options, Output};
use std::path::{Path, PathBuf};

pub const MULTS: [u32; 5] = [64, 128, 256, 512, 1024];
/// The gains offered, in dB.
pub const GAINS: [i32; 3] = [-6, -3, 0];

pub fn output_path(spec: &UpsampleSpec) -> PathBuf {
    spec.out_dir
        .join(format!("{}-DSD{}.{}", stem(&spec.input), spec.mult, spec.container.ext()))
}

/// Files decoded to a temporary WAV first (see `pcm.rs`; AIFF included); dsd-upsample reads DSF, DFF, WAV and FLAC itself.
pub const DECODED: [&str; 8] = ["aif", "aiff", "m4a", "mp4", "mp3", "aac", "ogg", "oga"];

/// The extension of a path in lower case, or nothing.
pub(crate) fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Whether the input is decoded to a temporary WAV first.
pub(crate) fn is_decoded(p: &Path) -> bool {
    DECODED.contains(&ext_of(p).as_str())
}

fn decode_to_wav(input: &Path, tmp: &Path, ctx: &Ctx) -> Result<(), EngineError> {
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
            ctx.progress((frames as f64 / b.total as f64 * 30.0).min(30.0), "Unpacking the audio");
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
    let opts = options(spec)?;
    ensure_dir(&spec.out_dir)?;
    let (want, replaces) = match super::resolve(ctx.output.clone().unwrap_or_else(|| output_path(spec)), spec.existing) {
        super::Target::Write(p, r) => (p, r),
        super::Target::Skip => {
            ctx.progress(100.0, "Skipped: the file is already there");
            return Ok(super::one_file_output(None, false, &spec.out_dir, String::new()));
        }
    };
    if let Some(need) = super::estimate::upsample_need(spec) {
        super::space::check_item(&need, super::space::free_bytes(&spec.out_dir), &spec.out_dir)?;
    }
    // A DSF input's own tag is carried over whole by dsd-upsample; a DFF output has no place for one.
    let from_pcm = !matches!(ext_of(&spec.input).as_str(), "dsf" | "dff" | "dsd");
    let tags = if from_pcm && spec.container == DsdContainer::Dsf {
        super::tags::read_audio_tags(&spec.input)
    } else {
        Vec::new()
    };
    let mut o = if is_decoded(&spec.input) {
        let tmp = spec.out_dir.join(format!(".{}.dsdtb-tmp.wav", stem(&spec.input)));
        let r = decode_to_wav(&spec.input, &tmp, ctx);
        let r = r.and_then(|_| {
            let inner = UpsampleSpec {
                input: tmp.clone(),
                existing: Existing::Replace,
                ..spec.clone()
            };
            let tmp_out = output_path(&inner);
            let mut o = run_native(&inner, &tmp_out, &opts, tags, ctx, 30.0)?;
            // the output is named after the original file
            std::fs::rename(&tmp_out, &want).map_err(|e| {
                let _ = std::fs::remove_file(&tmp_out);
                EngineError::failed(e)
            })?;
            o.outputs[0] = want.clone();
            Ok(o)
        });
        let _ = std::fs::remove_file(&tmp);
        r?
    } else {
        run_native(spec, &want, &opts, tags, ctx, 0.0)?
    };
    let out = o.outputs.pop();
    let mut done = super::one_file_output(out, replaces, &spec.out_dir, o.detail);
    super::add_data(&mut done, o.data);
    Ok(done)
}

/// The settings as dsd-upsample takes them; anything outside the closed lists is refused before a file is touched.
fn options(spec: &UpsampleSpec) -> Result<Options, EngineError> {
    if !MULTS.contains(&spec.mult) {
        return Err(EngineError::failed(format!("unsupported DSD rate DSD{}", spec.mult)));
    }
    if !GAINS.contains(&spec.gain_db) {
        return Err(EngineError::failed(format!(
            "unsupported gain {} dB (use -6, -3 or 0)",
            spec.gain_db
        )));
    }
    let mut opts = Options::new(Output::Dsd { mult: spec.mult });
    opts.order = spec.order as usize;
    opts.gain_db = f64::from(spec.gain_db);
    opts.cutoff = match spec.low_pass {
        LowPass::Auto => None,
        LowPass::Low => Some(Cutoff::Low),
        LowPass::Standard => Some(Cutoff::Standard),
        LowPass::Wide => Some(Cutoff::Wide),
    };
    opts.validate().map_err(EngineError::failed)?;
    Ok(opts)
}

fn run_native(
    spec: &UpsampleSpec,
    out: &Path,
    opts: &Options,
    tags: Vec<(String, String)>,
    ctx: &Ctx,
    base: f64,
) -> Result<EngineOutput, EngineError> {
    let out = out.to_path_buf();
    let file = FileOutput {
        tags,
        ..Default::default()
    };
    let name = spec.input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    ctx.message(0.0, &format!("Upsampling {name} to DSD{}", spec.mult));
    let mut hook = |done: u64, total: u64| {
        let pct = if total == 0 { 0.0 } else { done as f64 / total as f64 * 100.0 };
        ctx.progress(
            base + pct * (100.0 - base) / 100.0,
            &format!("Upsampling {name} to DSD{}", spec.mult),
        )
    };
    match convert_file_to(&spec.input, &out, opts, &file, Some(&mut hook)) {
        Ok(r) => {
            ctx.progress(100.0, "Done");
            let limited: u64 = r.counters.iter().map(|c| c.limited).sum();
            let clipped: u64 = r.counters.iter().map(|c| c.clipped).sum();
            Ok(EngineOutput {
                outputs: vec![out],
                detail: format!(
                    "{} Hz to {} Hz, {:.1} s, {} samples per channel, {limited} limited, {clipped} clipped",
                    r.in_rate, r.out_rate, r.seconds, r.out_samples
                ),
                data: Some(serde_json::json!({ "limited": limited, "clipped": clipped })),
            })
        }
        Err(dsd_upsample::Error::Cancelled) => Err(EngineError::Cancelled),
        Err(e) => Err(EngineError::failed(e)),
    }
}
