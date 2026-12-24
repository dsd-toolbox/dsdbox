//! Quick check of an audio file with the `audioproof` crate. A DSD file: levels, dynamic range, bands and
//! spectrum, as the library returns them. A PCM file (what Convert writes): levels and dynamic range, in an
//! object of the same shape; the library's spectrum and bands read a DSD bitstream. The object is written next to the other outputs
//! as `<name>.analysis.json` and also handed to the shell in `JobResult::data`.

use super::{ensure_dir, Ctx, EngineError, EngineOutput};
use crate::model::AnalyseSpec;
use audioproof::control::Control;
use audioproof::fileanalysis::{round2, StreamStats, DR_BLOCK_S, DR_TOP};
use serde_json::{json, Value};
use std::path::Path;

/// The PCM files that can be checked: everything Convert writes.
const PCM: [&str; 6] = ["wav", "flac", "oga", "aif", "aiff", "m4a"];

/// The highest PCM sample rate that is checked (32 x 48 kHz). The statistics keep 3 s of audio in memory, so a header
/// with an absurd rate would keep the whole file there.
const MAX_PCM_RATE: u32 = 1_536_000;

/// The most channels that are checked: a DSD file has at most 8, so Convert writes no more. They are kept in memory
/// like the rate, and an AIFF header can say 65535.
const MAX_PCM_CHANNELS: usize = 8;

struct Bridge<'a>(&'a Ctx);

impl Control for Bridge<'_> {
    fn progress(&self, fraction: f64, text: &str) {
        self.0.progress(fraction * 100.0, text);
    }
    fn cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

/// Levels and dynamic range of a PCM file at its own rate, with the library's statistics.
fn analyse_pcm(path: &Path, ext: &str, name: Option<&str>, ctx: &Ctx) -> Result<Value, EngineError> {
    let mut stats: Option<(u32, usize, StreamStats)> = None;
    let mut frames = 0u64;
    let mut split: Vec<Vec<f64>> = Vec::new();
    let damaged = super::pcm::decode(path, ctx, |b| {
        // The statistics divide by the rate and the channel count and cannot sort NaN: refuse those here.
        if !(1..=MAX_PCM_RATE).contains(&b.rate) {
            return Err(EngineError::failed(format!(
                "the file says its sample rate is {} Hz; only rates from 1 to {MAX_PCM_RATE} Hz can be checked",
                b.rate
            )));
        }
        if b.channels == 0 {
            return Err(EngineError::failed("the file says it has no channels"));
        }
        if b.channels > MAX_PCM_CHANNELS {
            return Err(EngineError::failed(format!(
                "the file says it has {} channels; only files with up to {MAX_PCM_CHANNELS} channels can be checked",
                b.channels
            )));
        }
        if !b.samples.iter().all(|x| x.is_finite()) {
            return Err(EngineError::failed(
                "the file is damaged: it has samples that are not numbers or are infinite",
            ));
        }
        let (rate, channels, st) =
            stats.get_or_insert_with(|| (b.rate, b.channels, StreamStats::new(b.channels, b.rate, DR_BLOCK_S, DR_TOP)));
        if (*rate, *channels) != (b.rate, b.channels) {
            return Err(EngineError::failed("the sample rate or channel count changes inside the file"));
        }
        split.resize(b.channels, Vec::new());
        for (c, out) in split.iter_mut().enumerate() {
            out.clear();
            out.extend(b.samples.iter().skip(c).step_by(b.channels).map(|x| f64::from(*x)));
        }
        st.update(&split);
        frames += (b.samples.len() / b.channels) as u64;
        if b.total > 0 {
            ctx.progress((frames as f64 / b.total as f64 * 95.0).min(95.0), "Reading the levels");
        }
        Ok(())
    })?;
    let Some((rate, channels, st)) = stats.filter(|_| frames > 0) else {
        return Err(EngineError::failed("the file has no audio"));
    };
    if damaged > 0 {
        return Err(EngineError::failed(format!(
            "the file is damaged: {damaged} blocks cannot be decoded"
        )));
    }
    // "dB SACD" is a level of the DSD signal; it says nothing about a PCM file.
    let pcm_only = |mut v: Value| {
        if let Some(o) = v.as_object_mut() {
            o.retain(|k, _| !k.ends_with("_db_sacd"));
        }
        v
    };
    let mut v = json!({
        "kind": "pcm_file", "name": name,
        "sha256": audioproof::dsd::sha256_path(path).map_err(EngineError::failed)?,
        "file": {"format": ext.to_uppercase(), "rate": rate, "channels": channels, "seconds": round2(frames as f64 / f64::from(rate))},
        "levels": st.levels().into_iter().map(pcm_only).collect::<Vec<_>>(),
        "level_overall": pcm_only(st.overall()), "pcm_rate": rate,
        "not_run": {"spectrum": "the spectrum is measured on DSD files only"},
    });
    match st.dr() {
        Ok(dr) => v["dr"] = dr,
        Err(e) => {
            v["dr"] = Value::Null;
            v["not_run"]["dr"] = json!(e.to_string());
        }
    }
    Ok(v)
}

pub fn run(spec: &AnalyseSpec, ctx: &Ctx) -> Result<EngineOutput, EngineError> {
    ensure_dir(&spec.out_dir)?;
    let name = spec.input.file_name().map(|s| s.to_string_lossy().into_owned());
    ctx.message(0.0, "Reading the file");
    let ext = spec
        .input
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let v = if PCM.contains(&ext.as_str()) {
        analyse_pcm(&spec.input, &ext, name.as_deref(), ctx)?
    } else {
        audioproof::fileanalysis::analyse_file(&spec.input, &Bridge(ctx), spec.spectrum, name.as_deref()).map_err(|e| match e {
            audioproof::Error::Cancelled => EngineError::Cancelled,
            e => EngineError::failed(e),
        })?
    };
    let out = spec
        .out_dir
        .join(format!("{}.analysis.json", name.unwrap_or_else(|| "file".into())));
    let text = serde_json::to_string_pretty(&v).map_err(EngineError::failed)?;
    std::fs::write(&out, text).map_err(EngineError::failed)?;
    ctx.progress(100.0, "Done");
    let peak = v["level_overall"]["peak_dbfs"].as_f64();
    let detail = match peak {
        Some(p) => format!("peak {p:.2} dBFS"),
        None => "analysed".into(),
    };
    Ok(EngineOutput {
        outputs: vec![out],
        detail,
        data: Some(v),
    })
}
