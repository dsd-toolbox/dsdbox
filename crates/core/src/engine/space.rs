//! What a conversion needs before it starts: disk space and time, in words for the shells.
//!
//! The figures come from the input's header, so they are known without reading the audio. Sizes are upper
//! bounds (FLAC and ALAC are counted as uncompressed). Times come from the conversions already done in this
//! session with the same settings; before the first one there is no estimate, and the text says so.

use super::{EngineError, Need};
use crate::model::{ConvertSpec, PcmFormat, StartCheck};
use dsd2pcm::{open_input, Input};
use std::path::Path;

/// Headers, tags and a cover, and room for the rest of the system.
pub(super) const MARGIN: u64 = 16 << 20;

/// `None` when the header cannot be read: the engine then fails with its own message. The reader is the one the
/// conversion uses: it checks every chunk size against the file, so a damaged file cannot hold up this check.
pub fn convert_need(spec: &ConvertSpec) -> Option<Need> {
    let Input::Dsd(f) = open_input(&spec.input).ok()? else {
        return None;
    };
    let info = f.info();
    let audio_secs = info.samples as f64 / f64::from(info.sample_rate);
    let pcm = |bytes: u64| (audio_secs * f64::from(spec.rate_hz)).ceil() as u64 * u64::from(info.channels) * bytes;
    let direct = spec.format == PcmFormat::Wav && spec.bits == 24;
    Some(Need {
        audio_secs,
        out_bytes: pcm(u64::from(spec.bits / 8)),
        // the 24-bit WAV of the first pass is there until the second pass ends
        temp_bytes: if direct { 0 } else { pcm(3) },
    })
}

/// Free bytes on the disk that holds `dir` (or would, when it does not exist yet). `None` when the system does
/// not say, as on some network folders; nothing is refused then.
pub fn free_bytes(dir: &Path) -> Option<u64> {
    let there = dir.ancestors().find(|p| p.is_dir())?;
    fs4::available_space(there).ok()
}

/// The check before each file.
pub(crate) fn check_item(need: &Need, free: Option<u64>, dir: &Path) -> Result<(), EngineError> {
    let bytes = need.out_bytes + need.temp_bytes + MARGIN;
    match free {
        Some(free) if free < bytes => Err(EngineError::Failed(format!(
            "Not enough free space in {}: this file needs up to {} and {} is free. Free some space or choose another folder, then use Retry.",
            dir.display(),
            size_words(bytes),
            size_words(free)
        ))),
        _ => Ok(()),
    }
}

/// The check of a whole list before Start. `needs` has one entry per file (`None`: header not readable) and
/// `time` the estimated seconds for the readable ones, if known.
pub(crate) fn check_list(needs: &[Option<Need>], free: Option<u64>, time: Option<f64>) -> StartCheck {
    let known: Vec<&Need> = needs.iter().flatten().collect();
    if known.is_empty() {
        return StartCheck {
            enough: true,
            ..Default::default()
        };
    }
    // the files are written one after another, so only the largest temporary file counts
    let need = known.iter().map(|n| n.out_bytes).sum::<u64>() + known.iter().map(|n| n.temp_bytes).max().unwrap_or(0) + MARGIN;
    let audio: f64 = known.iter().map(|n| n.audio_secs).sum();
    let enough = free.is_none_or(|f| f >= need);
    let mut text = format!("{} of audio. Needs up to {}", time_words(audio), size_words(need));
    match free {
        Some(f) if enough => text.push_str(&format!("; {} is free.", size_words(f))),
        Some(f) => text.push_str(&format!(
            ", but only {} is free: free some space or choose another folder.",
            size_words(f)
        )),
        None => text.push('.'),
    }
    match time {
        Some(t) => text.push_str(&format!(" Time: about {}.", time_words(t))),
        None => text.push_str(" The time is estimated once a file with this preset has finished."),
    }
    let unread = needs.len() - known.len();
    if unread > 0 {
        let files = if unread == 1 { "file" } else { "files" };
        text.push_str(&format!(" {unread} {files} could not be checked in advance."));
    }
    StartCheck {
        need_bytes: need,
        free_bytes: free,
        seconds: time,
        enough,
        text,
    }
}

/// Says how many files the check left out because their output is there already.
pub(crate) fn add_skipped(text: &mut String, skipped: usize) {
    if skipped == 0 {
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    let files = if skipped == 1 { "file is" } else { "files are" };
    text.push_str(&format!("{skipped} {files} already there and not counted."));
}

/// `850 MB`, `1.2 GB` (powers of ten, as file managers show them).
pub fn size_words(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 999.5e6 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{} MB", (b / 1e6).ceil())
    }
}

/// `40 s`, `12 min`, `2 h 5 min`.
pub fn time_words(secs: f64) -> String {
    let s = secs.max(1.0).round() as u64;
    if s < 60 {
        return format!("{s} s");
    }
    let m = (s + 30) / 60;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    fn need(out: u64, temp: u64) -> Need {
        Need {
            audio_secs: 240.0,
            out_bytes: out * MB,
            temp_bytes: temp * MB,
        }
    }

    #[test]
    fn a_full_disk_is_refused_in_words() {
        let dir = Path::new("music");
        assert!(check_item(&need(500, 500), Some(2000 * MB), dir).is_ok());
        assert!(check_item(&need(500, 500), None, dir).is_ok());
        // room for the result but not for the temporary file beside it
        let e = check_item(&need(500, 500), Some(700 * MB), dir).unwrap_err().to_string();
        assert!(
            e.starts_with("Not enough free space in music: this file needs up to 1.0 GB and 700 MB is free."),
            "{e}"
        );
    }

    #[test]
    fn a_list_counts_every_result_and_one_temporary_file() {
        let c = check_list(&[Some(need(500, 600)), Some(need(500, 700)), None], Some(5000 * MB), Some(90.0));
        assert_eq!(c.need_bytes, 1700 * MB + MARGIN);
        assert!(c.enough);
        assert_eq!(
            c.text,
            "8 min of audio. Needs up to 1.7 GB; 5.0 GB is free. Time: about 2 min. 1 file could not be checked in advance."
        );
        let c = check_list(&[Some(need(500, 600))], Some(100 * MB), None);
        assert!(!c.enough);
        assert!(c.text.contains("but only 100 MB is free"), "{}", c.text);
        assert!(c.text.contains("once a file with this preset has finished"), "{}", c.text);
    }

    #[test]
    fn nothing_is_said_about_files_that_cannot_be_read() {
        let c = check_list(&[None], Some(1), None);
        assert!(c.enough && c.text.is_empty());
    }

    #[test]
    fn sizes_and_times_read_well() {
        assert_eq!(size_words(1), "1 MB");
        assert_eq!(size_words(999_600_000), "1.0 GB");
        assert_eq!(time_words(0.2), "1 s");
        assert_eq!(time_words(59.6), "1 min");
        assert_eq!(time_words(3600.0), "1 h");
        assert_eq!(time_words(7500.0), "2 h 5 min");
    }
}
