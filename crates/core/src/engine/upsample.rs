//! Upsampling to DSD64 to DSD1024 with the `dsd-upsample` crate. DSD64 output needs PCM
//! input; DSD input goes to DSD128 and up.

use super::{ensure_dir, stem, Ctx, EngineError, EngineOutput};
use crate::model::{DsdContainer, Existing, JobSpec, LowPass, UpsampleSpec};
use dsd2pcm::wav::{WavFormat, WavWriter};
use dsd_upsample::dsd2pcm::Cutoff;
use dsd_upsample::{convert_file_to, FileOutput, Options, Output};
use std::path::{Path, PathBuf};
use symphonia::core::formats::FormatReader;

pub const MULTS: [u32; 5] = [64, 128, 256, 512, 1024];
/// The gains offered, in dB.
pub const GAINS: [i32; 3] = [-6, -3, 0];

pub fn output_path(spec: &UpsampleSpec) -> PathBuf {
    spec.out_dir
        .join(format!("{}-DSD{}.{}", stem(&spec.input), spec.mult, spec.container.ext()))
}

/// Files decoded here with symphonia first (AIFF included); dsd-upsample reads DSF, DFF, WAV and FLAC itself. The
/// vendored `dsd_measure::aiff` is used only inside dsd-measure's own content analysis and goes when that crate is
/// published with a reader we can share.
pub const DECODED: [&str; 8] = ["aif", "aiff", "m4a", "mp4", "mp3", "aac", "ogg", "oga"];

/// The extension of a path in lower case, or nothing.
pub(crate) fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Whether the input is decoded to a temporary WAV first.
pub(crate) fn is_decoded(p: &Path) -> bool {
    DECODED.contains(&ext_of(p).as_str())
}

/// Opens a PCM file with symphonia.
pub(crate) fn open_audio(input: &Path) -> Result<Box<dyn FormatReader>, EngineError> {
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    let file = std::fs::File::open(input).map_err(EngineError::failed)?;
    let mut hint = Hint::new();
    if let Some(e) = input.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| EngineError::failed(format!("cannot read this audio file: {e}")))
}

fn decode_to_wav(input: &Path, tmp: &Path, ctx: &Ctx) -> Result<(), EngineError> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::errors::Error as SErr;
    use symphonia::core::formats::TrackType;
    let mut fmt = open_audio(input)?;
    let track = fmt
        .default_track(TrackType::Audio)
        .ok_or_else(|| EngineError::failed("no audio track in this file"))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| EngineError::failed("no audio track in this file"))?
        .clone();
    let (id, total) = (track.id, track.num_frames.unwrap_or(0));
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| EngineError::failed(format!("this audio format cannot be decoded: {e}")))?;
    let mut writer: Option<WavWriter<std::io::BufWriter<std::fs::File>>> = None;
    let (mut frames, mut buf, mut bytes) = (0u64, Vec::<f32>::new(), Vec::<u8>::new());
    loop {
        if ctx.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let p = match fmt.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(EngineError::failed(e)),
        };
        if p.track_id != id {
            continue;
        }
        let b = match dec.decode(&p) {
            Ok(b) => b,
            Err(SErr::DecodeError(_)) => continue,
            Err(e) => return Err(EngineError::failed(e)),
        };
        let (ch, rate) = (b.spec().channels().count(), b.spec().rate());
        if writer.is_none() {
            let f = std::fs::File::create(tmp).map_err(EngineError::failed)?;
            writer = Some(WavWriter::new(std::io::BufWriter::new(f), WavFormat::I32, ch as u16, rate).map_err(EngineError::failed)?);
        }
        buf.resize(b.samples_interleaved(), 0.0);
        b.copy_to_slice_interleaved(&mut buf);
        bytes.clear();
        for x in &buf {
            bytes.extend_from_slice(&((f64::from(*x) * 2147483648.0).round().clamp(-2147483648.0, 2147483647.0) as i32).to_le_bytes());
        }
        writer.as_mut().unwrap().write_raw(&bytes).map_err(EngineError::failed)?;
        frames += (buf.len() / ch) as u64;
        if total > 0 {
            ctx.progress((frames as f64 / total as f64 * 30.0).min(30.0), "Decoding");
        }
    }
    writer
        .ok_or_else(|| EngineError::failed("the file has no audio"))?
        .finish()
        .map_err(EngineError::failed)?;
    Ok(())
}

pub fn run(spec: &UpsampleSpec, ctx: &Ctx) -> Result<EngineOutput, EngineError> {
    let opts = options(spec)?;
    ensure_dir(&spec.out_dir)?;
    let (want, replaces) = match super::resolve(output_path(spec), spec.existing) {
        super::Target::Write(p, r) => (p, r),
        super::Target::Skip => {
            ctx.progress(100.0, "Skipped: the file is already there");
            return Ok(super::one_file_output(None, false, &spec.out_dir, String::new()));
        }
    };
    super::estimate::check_space(&JobSpec::Upsample(UpsampleSpec {
        existing: Existing::Replace, // what was there is dealt with above
        ..spec.clone()
    }))?;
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
            std::fs::rename(&tmp_out, &want).map_err(EngineError::failed)?;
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
