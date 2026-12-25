//! The narrow adapter between the UI and whatever does the work. The UI and `model` only know this trait;
//! `FakeEngine` (timers, used by `--dump` and UI tests) and `CoreEngine` (dsdbox_core) implement it.

use crate::runs::RunsCall;
use crate::upsample::{self, Settings, Target};
use dsdbox_app::copy::{Effect, Reply, RequestId};
use dsdbox_core::{self as c, Estimate, FileEstimate};
use std::collections::HashMap;

pub type JobId = u64;

#[derive(Clone, Debug, PartialEq)]
pub struct MeasureResult {
    pub subject: String,
    /// (label, value) rows, shown as a table.
    pub rows: Vec<(String, String)>,
    pub verdict: String,
}

#[derive(Clone, Debug)]
pub enum Job {
    Convert {
        input: String,
        out_dir: String,
        preset: usize,
    },
    Upsample {
        input: String,
        out_dir: String,
        /// A place in `upsample::PRESETS`.
        preset: usize,
        set: Settings,
    },
    Measure {
        converter: usize,
        profile: usize,
    },
}

#[derive(Clone, Debug)]
pub enum Outcome {
    File {
        /// The file written.
        path: String,
        /// Samples that were limited or clipped, in words, when the engine counted them.
        counts: Option<String>,
    },
    Measured(MeasureResult),
}

#[derive(Clone, Debug)]
pub enum Ev {
    /// Percent 0..=100.
    Progress(JobId, f64),
    Finished(JobId, Result<Outcome, String>),
    /// For the Copy a disc page: the answer to an effect, or news of its copy.
    Copy(Reply),
    /// The answer to `Engine::estimate`; `None` when there is none.
    Estimate(Option<Estimate>),
    /// The answer to `Engine::runs`: the list as it is now, and what to tell the user.
    Runs {
        list: c::RunList,
        said: Option<String>,
    },
    /// The answer to `Engine::check_again`.
    Checked(Result<c::ExistingCheck, String>),
}

pub trait Engine {
    fn submit(&mut self, job: Job) -> JobId;
    /// Runs an effect of the Copy a disc page. Never waits: the answer is an `Ev::Copy`.
    fn run(&mut self, effect: Effect);
    /// Asks what these `Job::Upsample`s will write and take. Never waits: the answer is one `Ev::Estimate`.
    fn estimate(&mut self, jobs: Vec<Job>);
    /// Reads or changes the kept runs. Never waits: the answer is one `Ev::Runs`, in the order of the calls.
    fn runs(&mut self, call: RunsCall);
    /// Looks which files of a kept run are there already. Never waits: the answer is one `Ev::Checked`.
    fn check_again(&mut self, spec: c::JobSpec);
    /// Runs a kept run's job again. Its news are `Ev::Progress` and `Ev::Finished`, also for a disc.
    fn run_again(&mut self, spec: c::JobSpec) -> JobId;
    fn cancel(&mut self, id: JobId);
    /// Collect events. `dt_ms` is the time since the last call (only the fake engine uses it).
    fn poll(&mut self, dt_ms: u64) -> Vec<Ev>;
    fn convert_presets(&self) -> Vec<String>;
    fn profiles(&self) -> Vec<String>;
    /// Converters Measure can compare (empty when Measure cannot run).
    fn converters(&self) -> Vec<String>;
    /// Why Measure cannot run, if it cannot.
    fn measure_note(&self) -> Option<String>;
    /// Whether the tracks of a disc can be played.
    fn can_listen(&self) -> bool;
    /// True when the engine really reads and writes audio.
    fn is_real(&self) -> bool;
}

// ---------------------------------------------------------------- fake

enum Work {
    Job(Job),
    Probe(RequestId),
    Copy(c::JobSpec),
    Again(c::JobSpec),
}

struct FakeJob {
    work: Work,
    ms: u64,
    total: u64,
}

pub struct FakeEngine {
    next: JobId,
    jobs: HashMap<JobId, FakeJob>,
    /// Told at the next poll.
    news: Vec<Ev>,
    /// How many of a copy's files are there already.
    pub existing: usize,
    /// Tracks can be "played": there is no sound, and they do not end.
    pub listening: bool,
    pub history: c::RunHistory,
}

impl FakeEngine {
    pub fn new() -> Self {
        FakeEngine {
            next: 0,
            jobs: HashMap::new(),
            news: vec![],
            existing: 0,
            listening: false,
            history: c::RunHistory::in_memory(),
        }
    }
    /// What the simulated job would be on the core.
    fn spec(&self, job: &Job) -> c::JobSpec {
        match job.clone() {
            Job::Convert { input, out_dir, preset } => {
                let (format, bits, rate_hz) = FAKE_CONVERT[preset];
                c::JobSpec::Convert(c::ConvertSpec {
                    input: input.into(),
                    out_dir: out_dir.into(),
                    rate_hz,
                    format,
                    bits,
                    existing: Default::default(),
                    low_pass: Default::default(),
                    gain_db: 0,
                })
            }
            Job::Upsample {
                input,
                out_dir,
                preset,
                set,
            } => set.spec(upsample::target(preset), input, out_dir),
            Job::Measure { converter, .. } => c::JobSpec::Measure(c::MeasureSpec {
                converter: self.converters()[converter].clone(),
                profile: Default::default(),
                out_dir: "/music".into(),
            }),
        }
    }
    fn keep(&self, id: JobId, spec: &c::JobSpec, outcome: c::Outcome) {
        self.history.add(&fake_copy(id, spec, 100.0, 8000), &fake_result(id, spec, outcome));
    }
    fn start(&mut self, work: Work, total: u64) -> JobId {
        self.next += 1;
        self.jobs.insert(self.next, FakeJob { work, ms: 0, total });
        self.next
    }
}

const FAKE_CONVERT: [(c::PcmFormat, u32, u32); 3] = [
    (c::PcmFormat::Wav, 24, 88_200),
    (c::PcmFormat::Flac, 24, 176_400),
    (c::PcmFormat::Wav, 24, 44_100),
];

fn fake_name(spec: &c::JobSpec) -> String {
    let input = spec.input_label();
    input.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

pub fn fake_disc() -> c::DiscInfo {
    let titles = [
        ("Opening", 252.0),
        ("Second Movement", 363.0),
        ("Interlude", 167.0),
        ("Finale", 450.0),
    ];
    let tracks = (1..).zip(titles).map(|(number, (title, seconds))| c::TrackInfo {
        number,
        title: title.into(),
        seconds,
    });
    let tracks: Vec<c::TrackInfo> = tracks.collect();
    let area = |area, channels| c::AreaInfo {
        area,
        channels,
        tracks: tracks.clone(),
    };
    c::DiscInfo {
        title: "Test Album (demo disc)".into(),
        artist: "Example Quartet".into(),
        note: String::new(),
        areas: vec![area(c::AreaChoice::Stereo, 2), area(c::AreaChoice::Multichannel, 5)],
    }
}

fn fake_copy(id: JobId, spec: &c::JobSpec, pct: f64, elapsed_ms: u64) -> c::Job {
    c::Job {
        id,
        kind: spec.kind(),
        spec: spec.clone(),
        name: fake_name(spec),
        input: spec.input_label(),
        preset: spec.preset_label(),
        state: c::JobState::Running,
        pct,
        message: "Copying".into(),
        elapsed_ms,
        left: String::new(),
    }
}

fn fake_result(id: JobId, spec: &c::JobSpec, outcome: c::Outcome) -> c::JobResult {
    let folder = spec.out_dir().display().to_string();
    c::JobResult {
        id,
        kind: spec.kind(),
        name: fake_name(spec),
        input: spec.input_label(),
        preset: spec.preset_label(),
        output: folder.clone(),
        outputs: vec![],
        out_dir: folder,
        duration_ms: 8000,
        outcome,
        detail: String::new(),
        data: None,
    }
}

impl Engine for FakeEngine {
    fn submit(&mut self, job: Job) -> JobId {
        let total = match &job {
            Job::Convert { input, .. } | Job::Upsample { input, .. } => {
                (std::fs::metadata(input).map(|m| m.len()).unwrap_or(2_800_000) / 600).max(2500)
            }
            Job::Measure { .. } => 10_000,
        };
        self.start(Work::Job(job), total)
    }
    fn run(&mut self, effect: Effect) {
        let reply = match effect {
            Effect::Probe { request, .. } => {
                self.start(Work::Probe(request), 900);
                return;
            }
            Effect::Lookup(source) => Reply::Lookup(c::LookupInfo {
                key: source.lookup_key(),
                status: c::LookupStatus::NoMatch,
                title: String::new(),
                artist: String::new(),
                year: String::new(),
                cover: None,
            }),
            Effect::CheckExisting { request, spec } => Reply::Checked {
                request,
                result: Ok(c::ExistingCheck {
                    total: 8,
                    existing: self.existing,
                    folder: spec.out_dir().display().to_string(),
                }),
            },
            Effect::Submit(spec) => Reply::Submitted(self.start(Work::Copy(spec), 8000)),
            Effect::Cancel(id) => match self.jobs.remove(&id).map(|j| j.work) {
                Some(Work::Copy(spec)) => {
                    self.keep(id, &spec, c::Outcome::Cancelled);
                    Reply::Finished(fake_result(id, &spec, c::Outcome::Cancelled))
                }
                _ => return,
            },
            Effect::Play { request, .. } => Reply::Play(c::PlayNews {
                request,
                state: c::PlayState::Playing,
            }),
            Effect::CancelLookup(_) | Effect::StopPlaying | Effect::Notice(_) => return,
        };
        self.news.push(Ev::Copy(reply));
    }
    fn estimate(&mut self, jobs: Vec<Job>) {
        let files: Vec<FileEstimate> = jobs
            .iter()
            .map(|j| {
                let (rate, bits) = match j {
                    Job::Upsample { preset, .. } => match upsample::target(*preset) {
                        Target::Dsd(mult) => (44_100 * u64::from(mult), 1),
                        Target::Pcm(hz) => (u64::from(hz), 24),
                    },
                    _ => (0, 0),
                };
                // four minutes of stereo
                FileEstimate {
                    known: true,
                    bytes: 240 * rate * bits * 2 / 8,
                    seconds: 90.0,
                    ..Default::default()
                }
            })
            .collect();
        self.news.push(Ev::Estimate(Some(Estimate {
            bytes: files.iter().map(|f| f.bytes).sum(),
            seconds: files.iter().map(|f| f.seconds).sum(),
            free: Some(500_000_000_000),
            fits: true,
            large: false,
            files,
        })));
    }
    fn runs(&mut self, call: RunsCall) {
        let answer = call.apply(&self.history);
        self.news.push(answer);
    }
    fn check_again(&mut self, spec: c::JobSpec) {
        self.news.push(Ev::Checked(Ok(c::ExistingCheck {
            total: 1,
            existing: self.existing.min(1),
            folder: spec.out_dir().display().to_string(),
        })));
    }
    fn run_again(&mut self, spec: c::JobSpec) -> JobId {
        self.start(Work::Again(spec), 4000)
    }
    fn cancel(&mut self, id: JobId) {
        self.jobs.remove(&id);
    }
    fn poll(&mut self, dt: u64) -> Vec<Ev> {
        let mut out = std::mem::take(&mut self.news);
        let mut done = vec![];
        let mut ids: Vec<JobId> = self.jobs.keys().copied().collect();
        ids.sort();
        for id in ids {
            self.jobs.get_mut(&id).unwrap().ms += dt;
            let j = &self.jobs[&id];
            let pct = (j.ms as f64 / j.total as f64 * 100.0).min(100.0);
            let ended = pct >= 100.0;
            if ended {
                done.push(id);
            }
            if ended {
                match &j.work {
                    Work::Job(job) => self.keep(id, &self.spec(job), c::Outcome::Done),
                    Work::Copy(spec) | Work::Again(spec) => self.keep(id, spec, c::Outcome::Done),
                    Work::Probe(_) => {}
                }
            }
            let job = match &j.work {
                Work::Job(job) => job,
                Work::Again(spec) => {
                    out.push(Ev::Progress(id, pct));
                    if ended {
                        let path = spec.out_dir().display().to_string();
                        out.push(Ev::Finished(id, Ok(Outcome::File { path, counts: None })));
                    }
                    continue;
                }
                Work::Probe(request) => {
                    if ended {
                        let (request, result) = (*request, Ok(fake_disc()));
                        out.push(Ev::Copy(Reply::Probed { request, result }));
                    }
                    continue;
                }
                Work::Copy(spec) => {
                    out.push(Ev::Copy(if ended {
                        Reply::Finished(fake_result(id, spec, c::Outcome::Done))
                    } else {
                        Reply::Job(fake_copy(id, spec, pct, j.ms))
                    }));
                    continue;
                }
            };
            out.push(Ev::Progress(id, pct));
            if ended {
                let o = match job {
                    Job::Convert { input, out_dir, .. } | Job::Upsample { input, out_dir, .. } => {
                        let n = std::path::Path::new(input)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        Outcome::File {
                            path: format!("{}/{}.out", out_dir, n),
                            counts: Some("0 limited, 0 clipped".into()),
                        }
                    }
                    Job::Measure { converter, .. } => Outcome::Measured(MeasureResult {
                        subject: format!("converter {}", converter + 1),
                        rows: vec![
                            ("Peak level".into(), "-6.1 dBFS".into()),
                            ("Noise floor".into(), "-118 dB (20 Hz to 20 kHz)".into()),
                            ("Ultrasonic energy".into(), "Normal for DSD64".into()),
                            ("Clipping".into(), "None found".into()),
                        ],
                        verdict: "Healthy".into(),
                    }),
                };
                out.push(Ev::Finished(id, Ok(o)));
            }
        }
        for id in done {
            self.jobs.remove(&id);
        }
        out
    }
    fn convert_presets(&self) -> Vec<String> {
        vec![
            "WAV 24-bit / 88.2 kHz".into(),
            "FLAC 24-bit / 176.4 kHz".into(),
            "WAV 24-bit / 44.1 kHz".into(),
        ]
    }
    fn measure_note(&self) -> Option<String> {
        None
    }
    fn profiles(&self) -> Vec<String> {
        vec!["Quick check".into(), "Full analysis".into()]
    }
    fn converters(&self) -> Vec<String> {
        vec!["dsd2pcm 0.2.2".into(), "ffmpeg 7.1".into(), "SoX 14.4".into()]
    }
    fn can_listen(&self) -> bool {
        self.listening
    }
    fn is_real(&self) -> bool {
        false
    }
}
