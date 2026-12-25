//! `Engine` backed by `dsdbox_core`. Jobs run on the core's worker threads; what can take a while otherwise (listing a
//! disc, looking for existing files) runs on a short thread of its own so the screen never waits.

use crate::engine::*;
use crate::runs::RunsCall;
use crate::upsample;
use dsdbox_app::copy::{Effect, Reply, Source};
use dsdbox_core as c;
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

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
    /// The answers to the effects of the Copy a disc page.
    copy_tx: Sender<Reply>,
    copy_rx: Receiver<Reply>,
    est_tx: Sender<Option<c::Estimate>>,
    est_rx: Receiver<Option<c::Estimate>>,
    /// The kept runs: one thread carries out the calls, in their order. `None` once the engine ends.
    runs_calls: Option<Sender<RunsCall>>,
    runs_thread: Option<JoinHandle<()>>,
    /// Its answers, and those of `check_again`.
    runs_tx: Sender<Ev>,
    runs_rx: Receiver<Ev>,
    /// The jobs of `run_again`: a disc among them is not the Copy a disc page's.
    again: HashSet<JobId>,
}

/// A name or a removal that was asked for just before the app ends is still saved.
impl Drop for CoreEngine {
    fn drop(&mut self) {
        self.runs_calls = None;
        if let Some(t) = self.runs_thread.take() {
            let _ = t.join();
        }
    }
}

impl CoreEngine {
    /// Every job that finishes is kept in `runs`.
    pub fn new(runs: c::RunHistory) -> Self {
        let (core, rx) = c::Core::new();
        let runs = Arc::new(runs);
        core.keep_runs(runs.clone());
        let (runs_calls, calls) = channel::<RunsCall>();
        let (runs_tx, runs_rx) = channel();
        let answers = runs_tx.clone();
        let runs_thread = std::thread::spawn(move || {
            for call in calls {
                let _ = answers.send(call.apply(&runs));
            }
        });
        let (copy_tx, copy_rx) = channel();
        let (est_tx, est_rx) = channel();
        CoreEngine {
            core,
            rx,
            copy_tx,
            copy_rx,
            est_tx,
            est_rx,
            runs_calls: Some(runs_calls),
            runs_thread: Some(runs_thread),
            runs_tx,
            runs_rx,
            again: HashSet::new(),
        }
    }

    /// Finds a reply for the Copy a disc page on a thread of its own.
    fn answer(&self, find: impl FnOnce(&c::Core) -> Reply + Send + 'static) {
        let (tx, core) = (self.copy_tx.clone(), self.core.clone());
        std::thread::spawn(move || {
            let _ = tx.send(find(&core));
        });
    }
}

/// A reader that panics on a damaged disc fails the request; without an answer the page would wait for ever.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("unexpected error while reading the disc".into()))
}

fn probe(core: &c::Core, source: &Source) -> Result<c::DiscInfo, String> {
    match source {
        Source::Iso(path) => core.probe_iso(path),
        Source::Ps3 { host, port } => {
            let st = core.ps3_status(host, *port);
            if !st.reachable {
                Err(st.message)
            } else if !st.tool.installed {
                Err(st.tool.problem)
            } else {
                core.probe_ps3(host, *port)
            }
        }
    }
}

fn is_copy(kind: c::JobKind) -> bool {
    matches!(kind, c::JobKind::DiscIso | c::JobKind::DiscPs3)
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

    fn run(&mut self, effect: Effect) {
        match effect {
            Effect::Probe { request, source } => self.answer(move |core| Reply::Probed {
                request,
                result: guarded(|| probe(core, &source)),
            }),
            Effect::Lookup(Source::Iso(path)) => self.core.lookup_iso(&path),
            Effect::Lookup(Source::Ps3 { host, port }) => self.core.lookup_ps3(&host, port),
            Effect::CancelLookup(key) => self.core.lookup_cancel(&key),
            Effect::CheckExisting { request, spec } => self.answer(move |core| Reply::Checked {
                request,
                result: guarded(|| core.check_existing(&[spec])),
            }),
            Effect::Submit(spec) => {
                let _ = self.copy_tx.send(Reply::Submitted(self.core.submit(spec)));
            }
            Effect::Cancel(id) => self.core.cancel(id),
            Effect::Play {
                request,
                source,
                area,
                track,
            } => match source {
                Source::Iso(path) => self.core.play_iso(request, &path, area, track),
                Source::Ps3 { host, port } => self.core.play_ps3(request, &host, port, area, track),
            },
            Effect::StopPlaying => self.core.stop_playing(),
            Effect::Notice(_) => {} // the screen's
        }
    }

    fn estimate(&mut self, jobs: Vec<Job>) {
        let specs: Vec<c::JobSpec> = jobs.into_iter().filter_map(upsample_spec).collect();
        let (tx, core) = (self.est_tx.clone(), self.core.clone());
        // it reads the files' headers: a parser that panics costs the figures, not the page
        std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| core.estimate(&specs)));
            let _ = tx.send(r.ok());
        });
    }

    fn runs(&mut self, call: RunsCall) {
        if let Some(calls) = &self.runs_calls {
            let _ = calls.send(call);
        }
    }

    fn check_again(&mut self, spec: c::JobSpec) {
        let (tx, core) = (self.runs_tx.clone(), self.core.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Ev::Checked(guarded(|| core.check_existing(&[spec]))));
        });
    }

    fn run_again(&mut self, spec: c::JobSpec) -> JobId {
        let id = self.core.submit(spec);
        self.again.insert(id);
        id
    }

    fn cancel(&mut self, id: JobId) {
        self.core.cancel(id);
    }

    fn poll(&mut self, _dt: u64) -> Vec<Ev> {
        let mut out = vec![];
        // before the core's events: `Reply::Submitted` comes before the news of that job
        out.extend(self.copy_rx.try_iter().map(Ev::Copy));
        while let Ok(e) = self.est_rx.try_recv() {
            out.push(Ev::Estimate(e));
        }
        out.extend(self.runs_rx.try_iter());
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                c::Event::Job(j) if is_copy(j.kind) && !self.again.contains(&j.id) => out.push(Ev::Copy(Reply::Job(j))),
                c::Event::Job(j) => {
                    if j.state == c::JobState::Running {
                        out.push(Ev::Progress(j.id, j.pct));
                    }
                }
                c::Event::Result(r) if is_copy(r.kind) && !self.again.contains(&r.id) => {
                    self.core.remove(r.id);
                    out.push(Ev::Copy(Reply::Finished(r)));
                }
                c::Event::Result(r) => {
                    let res = match r.outcome {
                        c::Outcome::Done => Ok(Outcome::File {
                            path: r.output.clone(),
                            counts: r.data.as_ref().and_then(counts_text),
                        }),
                        c::Outcome::Failed(m) => Err(m),
                        c::Outcome::Cancelled => Err("cancelled".to_string()),
                    };
                    out.push(Ev::Finished(r.id, res));
                    self.again.remove(&r.id);
                    self.core.remove(r.id);
                }
                c::Event::Lookup(i) => out.push(Ev::Copy(Reply::Lookup(i))),
                c::Event::Play(p) => out.push(Ev::Copy(Reply::Play(p))),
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
    fn can_listen(&self) -> bool {
        c::CAN_LISTEN
    }
    fn is_real(&self) -> bool {
        true
    }
}
