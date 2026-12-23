//! `Engine` backed by `dsdbox_core`. Jobs run on the core's worker threads; disc probes (an ISO read
//! or a PS3 connection) run on a short thread of their own so the screen never waits.

use crate::engine::*;
use crate::upsample;
use dsdbox_core as c;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Probe ids live far above the core's job ids so they never collide.
const PROBE_BASE: JobId = 1 << 60;

/// Convert presets: (format, bits, rate in Hz).
pub const CONVERT: [(c::PcmFormat, u32, u32); 15] = [
    (c::PcmFormat::Wav, 24, 88_200),
    (c::PcmFormat::Wav, 24, 176_400),
    (c::PcmFormat::Wav, 24, 352_800),
    (c::PcmFormat::Flac, 24, 88_200),
    (c::PcmFormat::Flac, 24, 176_400),
    (c::PcmFormat::Flac, 24, 352_800),
    (c::PcmFormat::Aiff, 24, 88_200),
    (c::PcmFormat::Aiff, 24, 176_400),
    (c::PcmFormat::Wav, 16, 88_200),
    (c::PcmFormat::Flac, 16, 88_200),
    (c::PcmFormat::Aiff, 16, 88_200),
    (c::PcmFormat::OggFlac, 24, 88_200),
    (c::PcmFormat::OggFlac, 24, 176_400),
    (c::PcmFormat::OggFlac, 16, 88_200),
    (c::PcmFormat::Alac, 16, 88_200),
];

pub struct CoreEngine {
    core: c::Core,
    rx: Receiver<c::Event>,
    probe_tx: Sender<(JobId, Result<DiscInfo, String>)>,
    probe_rx: Receiver<(JobId, Result<DiscInfo, String>)>,
    est_tx: Sender<Option<c::Estimate>>,
    est_rx: Receiver<Option<c::Estimate>>,
    probes: HashSet<JobId>,
    next_probe: JobId,
    /// False in the tests: a disc copy must not depend on MusicBrainz being up.
    lookup: bool,
}

impl CoreEngine {
    pub fn new() -> Self {
        let (core, rx) = c::Core::new();
        let (probe_tx, probe_rx) = channel();
        let (est_tx, est_rx) = channel();
        CoreEngine {
            core,
            rx,
            probe_tx,
            probe_rx,
            est_tx,
            est_rx,
            probes: HashSet::new(),
            next_probe: PROBE_BASE,
            lookup: true,
        }
    }

    /// An engine that never asks MusicBrainz (tests).
    #[cfg(test)]
    pub fn without_lookup() -> Self {
        CoreEngine {
            lookup: false,
            ..Self::new()
        }
    }
}

fn mmss(secs: f64) -> String {
    let s = secs.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn area_name(a: c::AreaChoice) -> &'static str {
    match a {
        c::AreaChoice::Stereo => "Stereo",
        c::AreaChoice::Multichannel => "Multichannel",
        c::AreaChoice::Both => "Both",
    }
}

pub fn map_disc(d: c::DiscInfo) -> DiscInfo {
    let mut tracks = vec![];
    let mut names = vec![];
    let mut desc = vec![];
    for a in &d.areas {
        let n = area_name(a.area);
        names.push(n.to_string());
        desc.push(format!("{} {} ch", n, a.channels));
        for t in &a.tracks {
            tracks.push(TrackInfo {
                no: t.number,
                title: t.title.clone(),
                area: n.to_string(),
                len: mmss(t.seconds),
            });
        }
    }
    DiscInfo {
        title: d.title,
        areas: format!("{} ({})", names.len(), desc.join(", ")),
        area_names: names,
        tracks,
        note: String::new(),
    }
}

fn upsample_spec(job: Job) -> Option<c::JobSpec> {
    match job {
        Job::Upsample {
            input,
            out_dir,
            preset,
            set,
        } => Some(set.spec(upsample::target(preset), input, out_dir)),
        _ => None,
    }
}

/// What the limiter did, from a finished job's data; nothing for a file that was skipped.
fn counts_text(data: &serde_json::Value) -> Option<String> {
    let n = |k: &str| data.get(k).and_then(|v| v.as_u64());
    let clipped = n("clipped")?;
    Some(match n("limited") {
        Some(limited) => format!("{limited} limited, {clipped} clipped"),
        None => format!("{clipped} clipped"),
    })
}

impl Engine for CoreEngine {
    fn submit(&mut self, job: Job) -> JobId {
        let spec = match job {
            Job::Convert { input, out_dir, preset } => c::JobSpec::Convert(c::ConvertSpec {
                existing: c::Existing::default(),
                input: input.into(),
                out_dir: out_dir.into(),
                rate_hz: CONVERT[preset.min(CONVERT.len() - 1)].2,
                format: CONVERT[preset.min(CONVERT.len() - 1)].0,
                bits: CONVERT[preset.min(CONVERT.len() - 1)].1,
                low_pass: Default::default(),
                gain_db: 0,
            }),
            Job::Upsample {
                input,
                out_dir,
                preset,
                set,
            } => set.spec(upsample::target(preset), input, out_dir),
            Job::DiscProbe(src) => {
                self.next_probe += 1;
                let id = self.next_probe;
                self.probes.insert(id);
                let (tx, core, lookup) = (self.probe_tx.clone(), self.core.clone(), self.lookup);
                std::thread::spawn(move || {
                    let r = match src {
                        DiscSource::Iso(p) => {
                            let path = std::path::Path::new(&p);
                            let r = core.probe_iso(path).map(map_disc);
                            if r.is_ok() && lookup {
                                // names and cover art are looked up while the user looks at the tracks;
                                // the copy uses the result instead of asking again
                                core.lookup_iso(path);
                            }
                            r
                        }
                        DiscSource::Ps3 { host, port } => {
                            let st = core.ps3_status(&host, port);
                            if !st.reachable {
                                Err(st.message)
                            } else if !st.tool.installed {
                                Err(st.tool.problem)
                            } else {
                                let r = core.probe_ps3(&host, port).map(map_disc);
                                if r.is_ok() && lookup {
                                    core.lookup_ps3(&host, port);
                                }
                                r
                            }
                        }
                    };
                    let _ = tx.send((id, r));
                });
                return id;
            }
            Job::DiscCopy {
                source,
                out_dir,
                format,
                area,
            } => {
                let lookup = self.lookup;
                let area = Some(match area {
                    AreaPick::Stereo => c::AreaChoice::Stereo,
                    AreaPick::Multichannel => c::AreaChoice::Multichannel,
                    AreaPick::Both => c::AreaChoice::Both,
                });
                match source {
                    DiscSource::Iso(p) => c::JobSpec::DiscIso(c::IsoSpec {
                        existing: c::Existing::default(),
                        iso: PathBuf::from(p),
                        out_dir: out_dir.into(),
                        area,
                        tracks: vec![],
                        lookup,
                        container: if format == 1 { c::DsdContainer::Dff } else { c::DsdContainer::Dsf },
                    }),
                    DiscSource::Ps3 { host, port } => c::JobSpec::DiscPs3(c::Ps3Spec {
                        existing: c::Existing::default(),
                        host,
                        port,
                        out_dir: out_dir.into(),
                        container: if format == 1 { c::DsdContainer::Dff } else { c::DsdContainer::Dsf },
                        area,
                        tracks: vec![],
                        lookup,
                    }),
                }
            }
            Job::Measure { converter, profile } => {
                let name = self.converters().get(converter).cloned().unwrap_or_default();
                c::JobSpec::Measure(c::MeasureSpec {
                    converter: name,
                    profile: if profile == 1 {
                        c::MeasureProfile::Full
                    } else {
                        c::MeasureProfile::Quick
                    },
                    out_dir: c::default_output_dir(),
                })
            }
        };
        self.core.submit(spec)
    }

    fn estimate(&mut self, jobs: Vec<Job>) {
        let specs: Vec<c::JobSpec> = jobs.into_iter().filter_map(upsample_spec).collect();
        let (tx, core) = (self.est_tx.clone(), self.core.clone());
        // it reads the files' headers: a parser that panics costs the figures, not the page
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.estimate(&specs)));
            let _ = tx.send(r.ok());
        });
    }

    fn cancel(&mut self, id: JobId) {
        if self.probes.remove(&id) {
            return;
        }
        self.core.cancel(id);
    }

    fn poll(&mut self, _dt: u64) -> Vec<Ev> {
        let mut out = vec![];
        while let Ok((id, r)) = self.probe_rx.try_recv() {
            if self.probes.remove(&id) {
                out.push(Ev::Finished(id, r.map(Outcome::Disc)));
            }
        }
        while let Ok(e) = self.est_rx.try_recv() {
            out.push(Ev::Estimate(e));
        }
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                c::Event::Job(j) => {
                    if j.state == c::JobState::Running {
                        out.push(Ev::Progress(j.id, j.pct));
                        if !j.message.is_empty() {
                            out.push(Ev::Note(j.id, j.message.clone()));
                        }
                    }
                }
                c::Event::Result(r) => {
                    let res = match r.outcome {
                        c::Outcome::Done => match r.kind {
                            c::JobKind::DiscIso | c::JobKind::DiscPs3 => Ok(Outcome::Copied(r.out_dir.clone())),
                            _ => Ok(Outcome::File {
                                path: r.output.clone(),
                                counts: r.data.as_ref().and_then(counts_text),
                            }),
                        },
                        c::Outcome::Failed(m) => Err(m),
                        c::Outcome::Cancelled => Err("cancelled".to_string()),
                    };
                    out.push(Ev::Finished(r.id, res));
                    self.core.remove(r.id);
                }
                c::Event::Lookup(i) => out.push(Ev::Lookup(lookup_text(&i))),
                c::Event::Removed(_) => {}
            }
        }
        out
    }

    fn convert_presets(&self) -> Vec<String> {
        CONVERT
            .iter()
            .map(|(f, b, r)| format!("{} {}-bit / {} kHz", f.label(), b, *r as f64 / 1000.0))
            .collect()
    }
    fn disc_formats(&self, ps3: bool) -> Vec<String> {
        let _ = ps3;
        vec!["DSF".into(), "DFF".into()]
    }
    fn profiles(&self) -> Vec<String> {
        vec!["Quick check".into(), "Full analysis".into()]
    }
    fn converters(&self) -> Vec<String> {
        self.core
            .measure_status()
            .converters
            .into_iter()
            .filter(|c| c.available)
            .map(|c| c.name)
            .collect()
    }
    fn measure_note(&self) -> Option<String> {
        let s = self.core.measure_status();
        if s.tool.installed {
            None
        } else {
            Some(s.tool.problem)
        }
    }
    fn is_real(&self) -> bool {
        true
    }
}

/// The MusicBrainz state of the loaded disc, as one line for the Copy page.
fn lookup_text(i: &c::LookupInfo) -> String {
    match i.status {
        c::LookupStatus::Running => "MusicBrainz: looking up names and cover art…".into(),
        c::LookupStatus::Matched => {
            let year = if i.year.is_empty() {
                String::new()
            } else {
                format!(" ({})", i.year)
            };
            format!("MusicBrainz: {} · {}{}", i.title, i.artist, year)
        }
        c::LookupStatus::NoMatch => "MusicBrainz: no match; the disc's own text will be used".into(),
        c::LookupStatus::NoNetwork => "MusicBrainz: this Flatpak has no network access; the disc's own text will be used".into(),
        c::LookupStatus::Failed => "MusicBrainz busy or unreachable; the disc's own text will be used".into(),
    }
}
