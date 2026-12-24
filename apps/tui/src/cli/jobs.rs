//! `dsdbox upsample`, `convert` and `measure`: one job per file on the core, run one after another.

use super::args::{ConvertArgs, MeasureArgs, UpsampleArgs};
use dsdbox_core::{
    AnalyseSpec, ConvertSpec, Core, DsdContainer, Event, Existing, JobResult, JobSpec, Outcome, PcmFormat, UpsampleSpec, UPSAMPLE_GAIN_DB,
    UPSAMPLE_ORDER,
};
use dsdbox_sacd::text::{for_terminal, json_for_terminal};
use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;

fn existing(s: &str) -> Result<Existing, String> {
    match s {
        "skip" => Ok(Existing::Skip),
        "replace" => Ok(Existing::Replace),
        "keep-both" => Ok(Existing::KeepBoth),
        _ => Err(format!("--existing is skip, replace or keep-both, not {s:?}")),
    }
}

fn container(s: &str) -> Result<DsdContainer, String> {
    match s {
        "dsf" => Ok(DsdContainer::Dsf),
        "dff" => Ok(DsdContainer::Dff),
        _ => Err(format!("--container is dsf or dff, not {s:?}")),
    }
}

fn pcm_format(s: &str) -> Result<PcmFormat, String> {
    match s {
        "wav" => Ok(PcmFormat::Wav),
        "flac" => Ok(PcmFormat::Flac),
        "oga" | "ogg-flac" | "ogg_flac" => Ok(PcmFormat::OggFlac),
        "aiff" => Ok(PcmFormat::Aiff),
        "alac" | "m4a" => Ok(PcmFormat::Alac),
        _ => Err(format!("--to is wav, flac, oga, aiff or alac, not {s:?}")),
    }
}

fn out_dir(o: Option<PathBuf>) -> PathBuf {
    o.unwrap_or_else(dsdbox_core::default_output_dir)
}

pub fn upsample(a: UpsampleArgs) -> i32 {
    let (cont, ex) = match (container(&a.container), existing(&a.existing)) {
        (Ok(c), Ok(e)) => (c, e),
        (Err(e), _) | (_, Err(e)) => return usage("upsample", &e),
    };
    if ![64, 128, 256, 512, 1024].contains(&a.rate) {
        return usage("upsample", "--rate is 64 (PCM input only), 128, 256, 512 or 1024");
    }
    let out = out_dir(a.out);
    let specs = a
        .files
        .into_iter()
        .map(|input| {
            JobSpec::Upsample(UpsampleSpec {
                input,
                out_dir: out.clone(),
                mult: a.rate,
                container: cont,
                existing: ex,
                low_pass: Default::default(),
                gain_db: UPSAMPLE_GAIN_DB,
                order: UPSAMPLE_ORDER,
            })
        })
        .collect();
    run_jobs(specs, a.json)
}

pub fn convert(a: ConvertArgs) -> i32 {
    let (format, ex) = match (pcm_format(&a.to), existing(&a.existing)) {
        (Ok(f), Ok(e)) => (f, e),
        (Err(e), _) | (_, Err(e)) => return usage("convert", &e),
    };
    if a.bits != 16 && a.bits != 24 {
        return usage("convert", "--bits is 16 or 24");
    }
    if format == PcmFormat::Alac && a.bits != 16 {
        return usage("convert", "ALAC is 16-bit only: use --bits 16");
    }
    if ![88_200, 176_400, 352_800].contains(&a.pcm_rate) {
        return usage("convert", "--pcm-rate is 88200, 176400 or 352800");
    }
    let out = out_dir(a.out);
    let specs = a
        .files
        .into_iter()
        .map(|input| {
            JobSpec::Convert(ConvertSpec {
                input,
                out_dir: out.clone(),
                rate_hz: a.pcm_rate,
                format,
                bits: a.bits,
                existing: ex,
                low_pass: Default::default(),
                gain_db: 0,
            })
        })
        .collect();
    run_jobs(specs, a.json)
}

pub fn measure(a: MeasureArgs) -> i32 {
    let spec = JobSpec::Analyse(AnalyseSpec {
        input: a.file,
        out_dir: a.out.unwrap_or_else(|| PathBuf::from(".")),
        spectrum: a.spectrum,
    });
    run_jobs(vec![spec], a.json)
}

fn usage(cmd: &str, msg: &str) -> i32 {
    eprintln!("dsdbox {cmd}: {msg}");
    2
}

/// Submits every spec, prints progress on standard error and each result when it arrives. Exit code 1 when a job
/// failed, 130 when cancelled.
fn run_jobs(specs: Vec<JobSpec>, json: bool) -> i32 {
    let (core, rx) = Core::new();
    let mut pending: HashSet<u64> = specs.into_iter().map(|s| core.submit(s)).collect();
    let mut rc = 0;
    let mut last = (0u64, -1i64);
    while !pending.is_empty() {
        let Ok(ev) = rx.recv() else { break };
        match ev {
            Event::Job(j) if !json && pending.contains(&j.id) && j.state == dsdbox_core::JobState::Running => {
                let p = j.pct as i64;
                if last != (j.id, p) {
                    last = (j.id, p);
                    eprint!("\r{}: {p:3}%", for_terminal(&j.name));
                    let _ = std::io::stderr().flush();
                }
            }
            Event::Result(r) if pending.remove(&r.id) => {
                if !json {
                    eprint!("\r");
                }
                rc = rc.max(report(&r, json));
            }
            _ => {}
        }
    }
    rc
}

/// Text that may have several lines, each safe for the terminal: file names in it can hold escape sequences.
fn lines(s: &str) -> String {
    s.lines().map(for_terminal).collect::<Vec<_>>().join("\n")
}

fn report(r: &JobResult, json: bool) -> i32 {
    if json {
        println!("{}", json_for_terminal(&serde_json::to_string(r).unwrap_or_default()));
    }
    match &r.outcome {
        Outcome::Done => {
            if !json {
                match (&r.data, r.output.is_empty()) {
                    (Some(d), _) => println!("{}", json_for_terminal(&serde_json::to_string_pretty(d).unwrap_or_default())),
                    (None, false) => println!("{}", for_terminal(&r.output)),
                    (None, true) => println!("{}: done", for_terminal(&r.name)),
                }
                if !r.detail.is_empty() {
                    eprintln!("{}", lines(&r.detail));
                }
            }
            0
        }
        Outcome::Failed(e) => {
            eprintln!("{}: {}", for_terminal(&r.name), lines(e));
            1
        }
        Outcome::Cancelled => {
            eprintln!("{}: cancelled", for_terminal(&r.name));
            130
        }
    }
}
