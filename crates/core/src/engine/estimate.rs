//! What a conversion will take: output size, working time and free disk space, worked out from the input's
//! header before anything is written. The same figures refuse a job that does not fit on the disk.

use super::EngineError;
use crate::model::{Estimate, Existing, FileEstimate, JobSpec, PcmFormat};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Above this many bytes of output the shells warn (20 GB).
pub const LARGE: u64 = 20_000_000_000;

/// Room for headers, padding and a carried tag.
const OVERHEAD: u64 = 64 * 1024;

/// How long a job takes per unit of work: a first guess, then what the last job on this computer needed.
/// The unit is one second of audio, scaled by the output rate and by how the channels spread over the processors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// Seconds for one second of audio to DSD256, when every channel has a processor of its own.
    pub upsample: f64,
    /// Seconds for one second of one channel to PCM, times the number of processors.
    pub convert: f64,
}

impl Default for Speed {
    fn default() -> Self {
        // 105 s for 20 minutes of stereo to DSD256 (19 Dec 2026).
        Speed {
            upsample: 0.0875,
            convert: 0.05,
        }
    }
}

/// Length and shape of an audio file, from its header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Audio {
    pub seconds: f64,
    pub channels: u64,
    pub rate: u32,
}

/// `None` when the file cannot be read or does not say how long it is.
pub fn probe(path: &Path) -> Option<Audio> {
    use dsd2pcm::io::DsdRead;
    let open = || File::open(path).ok().map(BufReader::new);
    let info = match super::upsample::ext_of(path).as_str() {
        "dsf" => dsd2pcm::dsf::DsfReader::new(open()?).ok()?.info(),
        "dff" => dsd2pcm::dff::DffReader::new(open()?).ok()?.info(),
        _ => return probe_pcm(path),
    };
    Some(Audio {
        seconds: info.samples as f64 / f64::from(info.sample_rate.max(1)),
        channels: u64::from(info.channels),
        rate: info.sample_rate,
    })
}

fn probe_pcm(path: &Path) -> Option<Audio> {
    let fmt = super::upsample::open_audio(path).ok()?;
    let track = fmt.default_track(symphonia::core::formats::TrackType::Audio)?;
    let params = track.codec_params.as_ref()?.audio()?;
    let rate = params.sample_rate?;
    Some(Audio {
        seconds: track.num_frames? as f64 / f64::from(rate.max(1)),
        channels: params.channels.as_ref().map_or(2, |c| c.count() as u64),
        rate,
    })
}

fn processors() -> u64 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u64)
}

/// Test hook: `units` panics on an input with this file name, as a parser with a bug would.
#[cfg(test)]
pub(crate) const PANICS: &str = "units-panics.dsf";

/// The work a job is, in the units of [`Speed`]; `None` for other kinds of job and unreadable inputs.
pub fn units(spec: &JobSpec) -> Option<f64> {
    #[cfg(test)]
    if matches!(spec, JobSpec::Convert(s) if s.input.ends_with(PANICS)) {
        panic!("test hook: units");
    }
    Some(match spec {
        JobSpec::Upsample(s) => upsample_units(&probe(&s.input)?, s.mult, processors()),
        JobSpec::Convert(s) => convert_units(&probe(&s.input)?, processors()),
        _ => return None,
    })
}

fn upsample_units(a: &Audio, mult: u32, processors: u64) -> f64 {
    // one thread per channel
    a.seconds * f64::from(mult) / 256.0 * a.channels.div_ceil(processors.max(1)) as f64
}

fn convert_units(a: &Audio, processors: u64) -> f64 {
    a.seconds * a.channels as f64 / processors.max(1) as f64
}

fn pcm_bytes(a: &Audio, rate: u32, bytes_per_sample: u64) -> u64 {
    (a.seconds * f64::from(rate)).ceil() as u64 * bytes_per_sample * a.channels + OVERHEAD
}

fn dsd_bytes(a: &Audio, mult: u32) -> u64 {
    (a.seconds * 44_100.0 * f64::from(mult) / 8.0).ceil() as u64 * a.channels + OVERHEAD
}

/// The figures for one job; `None` when the input does not say how long it is.
pub fn file(spec: &JobSpec, speed: Speed) -> Option<FileEstimate> {
    let (output, existing) = match spec {
        JobSpec::Upsample(s) => (super::upsample::output_path(s), s.existing),
        JobSpec::Convert(s) => (super::convert::output_path(s), s.existing),
        _ => return None,
    };
    if existing == Existing::Skip && output.exists() {
        return Some(FileEstimate {
            known: true,
            ..Default::default()
        });
    }
    let e = match spec {
        JobSpec::Upsample(s) => {
            let a = probe(&s.input)?;
            FileEstimate {
                known: true,
                bytes: dsd_bytes(&a, s.mult),
                // inputs decoded here first go through a 32-bit WAV
                temp_bytes: if super::upsample::is_decoded(&s.input) {
                    pcm_bytes(&a, a.rate, 4)
                } else {
                    0
                },
                seconds: upsample_units(&a, s.mult, processors()) * speed.upsample,
            }
        }
        JobSpec::Convert(s) => {
            let a = probe(&s.input)?;
            FileEstimate {
                known: true,
                // for FLAC and ALAC this is the size before compression: an upper bound
                bytes: pcm_bytes(&a, s.rate_hz, u64::from(s.bits / 8)),
                temp_bytes: if s.format == PcmFormat::Wav && s.bits == 24 {
                    0
                } else {
                    pcm_bytes(&a, s.rate_hz, 3)
                },
                seconds: convert_units(&a, processors()) * speed.convert,
            }
        }
        _ => return None,
    };
    Some(e)
}

/// The figures for a queue that goes to one folder.
pub fn queue(specs: &[JobSpec], speed: Speed) -> Estimate {
    let files: Vec<FileEstimate> = specs.iter().map(|s| file(s, speed).unwrap_or_default()).collect();
    let free = specs.first().and_then(|s| free_space(s.out_dir()));
    total(files, free)
}

fn total(files: Vec<FileEstimate>, free: Option<u64>) -> Estimate {
    let bytes: u64 = files.iter().map(|f| f.bytes).sum();
    let temp = files.iter().map(|f| f.temp_bytes).max().unwrap_or(0);
    Estimate {
        bytes,
        seconds: files.iter().map(|f| f.seconds).sum(),
        free,
        fits: free.is_none_or(|f| bytes + temp <= f),
        large: bytes > LARGE,
        files,
    }
}

/// Free bytes on the disk a folder is on, or will be on when it does not exist yet.
pub fn free_space(dir: &Path) -> Option<u64> {
    let there = dir.ancestors().find(|p| p.is_dir())?;
    fs4::available_space(there).ok()
}

/// Refuses a job whose output does not fit. A job whose size is unknown is let through.
pub(crate) fn check_space(spec: &JobSpec) -> Result<(), EngineError> {
    let Some(e) = file(spec, Speed::default()) else {
        return Ok(());
    };
    match free_space(spec.out_dir()) {
        Some(free) => refuse(&e, free),
        None => Ok(()),
    }
}

fn refuse(e: &FileEstimate, free: u64) -> Result<(), EngineError> {
    let need = e.bytes + e.temp_bytes;
    if need <= free {
        return Ok(());
    }
    Err(EngineError::failed(format!(
        "not enough disk space: this file needs about {}, and {} are free. Choose another folder or a lower rate",
        size_text(need),
        size_text(free)
    )))
}

/// `3.4 GB`, `120 MB`.
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{:.0} MB", (bytes as f64 / 1e6).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALBUM: Audio = Audio {
        seconds: 1200.0,
        channels: 2,
        rate: 2_822_400,
    };

    #[test]
    fn sizes_follow_rate_length_and_channels() {
        // 20 minutes of stereo at DSD256: 11.2896 MHz / 8 * 1200 s * 2 channels
        assert_eq!(dsd_bytes(&ALBUM, 256) - OVERHEAD, 3_386_880_000);
        assert_eq!(pcm_bytes(&ALBUM, 176_400, 3) - OVERHEAD, 1_270_080_000);
    }

    #[test]
    fn channels_beyond_the_processors_take_turns() {
        let six = Audio { channels: 6, ..ALBUM };
        assert_eq!(upsample_units(&ALBUM, 256, 8), 1200.0);
        assert_eq!(upsample_units(&six, 256, 8), 1200.0);
        assert_eq!(upsample_units(&six, 256, 4), 2400.0);
        assert_eq!(upsample_units(&six, 128, 4), 1200.0);
    }

    #[test]
    fn a_job_that_does_not_fit_is_refused_with_the_figures() {
        let e = FileEstimate {
            known: true,
            bytes: 3_400_000_000,
            temp_bytes: 600_000_000,
            seconds: 1.0,
        };
        assert!(refuse(&e, 4_000_000_000).is_ok());
        let m = refuse(&e, 3_900_000_000).unwrap_err().to_string();
        assert!(m.contains("4.0 GB") && m.contains("3.9 GB"), "{m}");
    }

    #[test]
    fn a_queue_adds_up_and_warns_above_20_gb() {
        let f = |bytes, temp_bytes| FileEstimate {
            known: true,
            bytes,
            temp_bytes,
            seconds: 10.0,
        };
        // the temporary files exist one at a time
        let e = total(vec![f(8, 3), f(8, 2)], Some(19));
        assert!(e.fits && !e.large);
        assert_eq!((e.bytes, e.seconds), (16, 20.0));
        assert!(!total(vec![f(8, 3), f(8, 2)], Some(18)).fits);
        assert!(total(vec![f(LARGE, 0), f(1, 0)], None).large);
        assert!(total(vec![f(LARGE, 0)], None).fits);
    }

    #[test]
    fn the_free_space_of_a_folder_that_is_not_there_yet_is_its_disks() {
        let d = tempfile::tempdir().unwrap();
        assert!(free_space(&d.path().join("a/b/c")).unwrap() > 0);
    }
}
