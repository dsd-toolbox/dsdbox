//! `Core`: the job list, the queue and the results, with real engines on worker threads.
//! No UI types. A shell calls [`Core::submit`] and friends, and reads [`Event`]s from the
//! receiver that [`Core::new`] returns (or polls [`Core::jobs`]).

use crate::converters::{self, ConverterSearch};
use crate::engine::estimate::{self, Speed};
use crate::engine::names::Names;
use crate::engine::player::{Disc, Player};
use crate::engine::ps3::{self, Ps3Backend, SacdPs3};
use crate::engine::{self, Ctx, EngineError, EngineOutput};
use crate::history::RunHistory;
use crate::login::LoginEntry;
use crate::model::*;
use crate::mount::MountSpec;
use crate::sacdfs::{self, SacdfsSearch};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const NO_LOGIN: &str = "the system does not say where your settings are";

struct Rec {
    job: Job,
    cancel: Arc<AtomicBool>,
    started: Option<Instant>,
    /// The file a conversion or an upsampling writes.
    output: Option<PathBuf>,
}

/// The settings that decide how fast a conversion runs.
type SpeedKey = (u32, PcmFormat, u32);

fn speed_key(s: &ConvertSpec) -> SpeedKey {
    (s.rate_hz, s.format, s.bits)
}

struct State {
    next_id: JobId,
    jobs: Vec<Rec>,
    results: Vec<JobResult>,
    /// The output files of every job so far, also of those that were removed from the list.
    names: Names,
    /// Seconds of audio converted per second, from the newest conversion with the same settings; used by `check_start`.
    speed: HashMap<SpeedKey, f64>,
}

struct Inner {
    st: Mutex<State>,
    tx: Sender<Event>,
    ps3: Arc<dyn Ps3Backend>,
    max_parallel: AtomicUsize,
    /// How fast this computer was at the last job of each kind; used by `estimate`.
    speed: Mutex<Speed>,
    /// Where finished jobs are kept, when the shell asked for it.
    history: OnceLock<Arc<RunHistory>>,
    player: Player,
}

/// Cheap to clone; every clone is the same core.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `~/Music/dsdbox` (or the user profile on Windows). An existing `~/Music/DSD Toolbox`, the folder of the
/// app's earlier name, is kept in use when there is no `~/Music/dsdbox` yet.
pub fn default_output_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    output_dir_in(&home.join("Music"))
}

/// The output folder inside a Music folder: `dsdbox`, unless only the legacy `DSD Toolbox` exists.
pub fn output_dir_in(music: &Path) -> PathBuf {
    let new = music.join("dsdbox");
    let legacy = music.join("DSD Toolbox");
    if !new.exists() && legacy.is_dir() {
        legacy
    } else {
        new
    }
}

impl Core {
    /// A core with the built-in backends: the Rust SACD crate for ISO files and PS3.
    pub fn new() -> (Core, Receiver<Event>) {
        Core::with_ps3_backend(Arc::new(SacdPs3))
    }

    /// A core with another PS3 backend (the future Rust client, or a test double).
    pub fn with_ps3_backend(ps3: Arc<dyn Ps3Backend>) -> (Core, Receiver<Event>) {
        let (tx, rx) = channel();
        let inner = Inner {
            st: Mutex::new(State {
                next_id: 1,
                jobs: Vec::new(),
                results: Vec::new(),
                names: Names::default(),
                speed: HashMap::new(),
            }),
            tx,
            ps3,
            max_parallel: AtomicUsize::new(1),
            speed: Mutex::new(Speed::default()),
            history: OnceLock::new(),
            player: Player::default(),
        };
        (Core { inner: Arc::new(inner) }, rx)
    }

    /// Keeps every job that finishes from now on in `history`, and learns from the runs in it which input owns
    /// which output file. Only the first call counts.
    pub fn keep_runs(&self, history: Arc<RunHistory>) {
        let files = history.files();
        if self.inner.history.set(history).is_ok() {
            let mut st = lock(&self.inner.st);
            for (spec, output) in &files {
                st.names.learn(spec, output);
            }
        }
    }

    /// How many jobs run at once (default 1: each engine already uses every core).
    pub fn set_max_parallel(&self, n: usize) {
        self.inner.max_parallel.store(n.max(1), Ordering::Relaxed);
        self.dispatch();
    }

    fn emit(&self, e: Event) {
        let _ = self.inner.tx.send(e);
    }

    /// Adds a job to the queue and starts it when a slot is free.
    pub fn submit(&self, spec: JobSpec) -> JobId {
        let name = match &spec {
            JobSpec::Convert(s) => file_name(&s.input),
            JobSpec::Upsample(s) => file_name(&s.input),
            JobSpec::DiscIso(s) => file_name(&s.iso),
            JobSpec::DiscPs3(s) => format!("{}:{}", s.host, s.port),
            JobSpec::Measure(s) => s.converter.clone(),
            JobSpec::Analyse(s) => file_name(&s.input),
        };
        let job_ev;
        let id;
        {
            let mut st = lock(&self.inner.st);
            id = st.next_id;
            st.next_id += 1;
            let output = st.names.take(&spec);
            let job = Job {
                id,
                kind: spec.kind(),
                name,
                input: spec.input_label(),
                preset: spec.preset_label(),
                spec,
                state: JobState::Queued,
                pct: 0.0,
                message: String::new(),
                elapsed_ms: 0,
                left: String::new(),
            };
            job_ev = job.clone();
            st.jobs.push(Rec {
                job,
                cancel: Arc::new(AtomicBool::new(false)),
                started: None,
                output,
            });
        }
        self.emit(Event::Job(job_ev));
        self.dispatch();
        id
    }

    fn dispatch(&self) {
        loop {
            let start = {
                let mut st = lock(&self.inner.st);
                let running = st.jobs.iter().filter(|r| r.job.state == JobState::Running).count();
                if running >= self.inner.max_parallel.load(Ordering::Relaxed) {
                    return;
                }
                let Some(r) = st.jobs.iter_mut().find(|r| r.job.state == JobState::Queued) else {
                    return;
                };
                r.job.state = JobState::Running;
                r.started = Some(Instant::now());
                (r.job.clone(), r.cancel.clone(), r.output.clone())
            };
            self.emit(Event::Job(start.0.clone()));
            let core = self.clone();
            let (job, cancel, output) = start;
            std::thread::Builder::new()
                .name(format!("job-{}", job.id))
                .stack_size(8 << 20)
                .spawn(move || core.work(job, cancel, output))
                .expect("spawn worker");
        }
    }

    fn work(&self, job: Job, cancel: Arc<AtomicBool>, output: Option<PathBuf>) {
        let id = job.id;
        let core = self.clone();
        let mut ctx = Ctx::new(cancel, move |pct, msg| core.progress(id, pct, msg));
        ctx.output = output;
        let spec = job.spec.clone();
        let ps3 = self.inner.ps3.clone();
        // This reads the user's file too: a parser that panics here only costs the speed figure, not the worker.
        let units = std::panic::catch_unwind(|| estimate::units(&spec)).unwrap_or(None);
        let t0 = Instant::now();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_engine(&spec, &ctx, ps3.as_ref())));
        let r = match r {
            Ok(r) => r,
            Err(_) => Err(EngineError::Failed(crate::words::PANICKED.into())),
        };
        if let (Some(units), Ok(o)) = (units, &r) {
            self.learn_speed(&spec, units, t0.elapsed(), !o.outputs.is_empty());
        }
        self.note_speed(id, &spec, &r);
        self.finish(id, r);
        self.dispatch();
    }

    /// Remembers how long a finished job took per unit of work. Very short jobs say little and are left out.
    fn learn_speed(&self, spec: &JobSpec, units: f64, took: Duration, wrote: bool) {
        if !wrote || took < Duration::from_secs(1) || units <= 0.0 {
            return;
        }
        let v = took.as_secs_f64() / units;
        let mut s = lock(&self.inner.speed);
        match spec {
            JobSpec::Upsample(_) => s.upsample = v,
            JobSpec::Convert(_) => s.convert = v,
            _ => {}
        }
    }

    /// Remembers how fast a conversion went, for the estimates of `check_start`.
    fn note_speed(&self, id: JobId, spec: &JobSpec, r: &Result<EngineOutput, EngineError>) {
        let (JobSpec::Convert(c), Ok(out)) = (spec, r) else { return };
        if out.outputs.is_empty() {
            return; // skipped: nothing was converted
        }
        let Some(need) = engine::space::convert_need(c) else { return };
        let mut st = lock(&self.inner.st);
        let took = st.jobs.iter().find(|r| r.job.id == id).and_then(|r| r.started).map(|s| s.elapsed());
        if let Some(t) = took.map(|t| t.as_secs_f64()).filter(|t| *t > 0.0 && need.audio_secs > 0.0) {
            st.speed.insert(speed_key(c), need.audio_secs / t);
        }
    }

    fn progress(&self, id: JobId, pct: f64, msg: &str) {
        let ev = {
            let mut st = lock(&self.inner.st);
            let Some(r) = st.jobs.iter_mut().find(|r| r.job.id == id) else {
                return;
            };
            if r.job.state != JobState::Running {
                return;
            }
            if pct > 0.0 || r.job.pct == 0.0 {
                r.job.pct = pct;
            }
            if !msg.is_empty() {
                r.job.message = msg.to_string();
            }
            r.job.elapsed_ms = r.started.map_or(0, |s| s.elapsed().as_millis() as u64);
            r.job.left = left_words(r.job.elapsed_ms, r.job.pct);
            r.job.clone()
        };
        self.emit(Event::Job(ev));
    }

    fn finish(&self, id: JobId, r: Result<EngineOutput, EngineError>) {
        let ended = {
            let mut st = lock(&self.inner.st);
            let State { jobs, results, .. } = &mut *st;
            jobs.iter_mut().find(|r| r.job.id == id).map(|rec| end(rec, results, r))
        };
        self.emit_end(ended);
    }

    fn emit_end(&self, ended: Option<(Job, JobResult)>) {
        if let Some((job, result)) = ended {
            // before the event: a shell that hears of the result finds the run in the list
            if let Some(h) = self.inner.history.get() {
                h.add(&job, &result);
            }
            self.emit(Event::Job(job));
            self.emit(Event::Result(result));
        }
    }

    /// Cancels a queued or running job. A running engine stops within a fraction of a
    /// second (at its next progress call) and removes its partial output.
    pub fn cancel(&self, id: JobId) {
        let ended = {
            // The state is read and changed under one lock: `dispatch` cannot start a queued job in between.
            let mut st = lock(&self.inner.st);
            let State { jobs, results, .. } = &mut *st;
            match jobs.iter_mut().find(|r| r.job.id == id) {
                Some(r) if r.job.state == JobState::Queued => Some(end(r, results, Err(EngineError::Cancelled))),
                Some(r) if r.job.state == JobState::Running => {
                    r.cancel.store(true, Ordering::Relaxed);
                    None
                }
                _ => None,
            }
        };
        self.emit_end(ended);
    }

    /// Cancels every job that is not finished.
    pub fn cancel_all(&self) {
        let ids: Vec<JobId> = lock(&self.inner.st)
            .jobs
            .iter()
            .filter(|r| !r.job.state.is_finished())
            .map(|r| r.job.id)
            .collect();
        for id in ids {
            self.cancel(id);
        }
    }

    /// Cancels everything, listening too, and waits until the engines have stopped and removed their partial output, for at most
    /// `timeout`. Called when the app ends. True when nothing runs any more.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.stop_playing();
        let t0 = Instant::now();
        loop {
            // again on every round: a queued job may have started between the listing and its cancel
            self.cancel_all();
            if self.jobs().iter().all(|j| j.state.is_finished()) {
                return true;
            }
            if t0.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Removes a finished job from the job list (its result stays in Results).
    pub fn remove(&self, id: JobId) {
        let removed = {
            let mut st = lock(&self.inner.st);
            let n = st.jobs.len();
            st.jobs.retain(|r| !(r.job.id == id && r.job.state.is_finished()));
            st.jobs.len() != n
        };
        if removed {
            self.emit(Event::Removed(id));
        }
    }

    /// Runs a failed or cancelled job again (as a new job); the old one is removed.
    pub fn retry(&self, id: JobId) -> Option<JobId> {
        let spec = {
            let st = lock(&self.inner.st);
            let r = st.jobs.iter().find(|r| r.job.id == id)?;
            matches!(r.job.state, JobState::Failed | JobState::Cancelled).then(|| r.job.spec.clone())?
        };
        self.remove(id);
        Some(self.submit(spec))
    }

    pub fn jobs(&self) -> Vec<Job> {
        lock(&self.inner.st).jobs.iter().map(|r| r.job.clone()).collect()
    }

    pub fn job(&self, id: JobId) -> Option<Job> {
        lock(&self.inner.st).jobs.iter().find(|r| r.job.id == id).map(|r| r.job.clone())
    }

    pub fn results(&self) -> Vec<JobResult> {
        lock(&self.inner.st).results.clone()
    }

    pub fn clear_results(&self) {
        lock(&self.inner.st).results.clear();
    }

    /// Blocks until the job has finished, or the timeout passes. For tests and scripts.
    pub fn wait(&self, id: JobId, timeout: Duration) -> Option<Job> {
        let t0 = Instant::now();
        loop {
            let j = self.job(id)?;
            if j.state.is_finished() {
                return Some(j);
            }
            if t0.elapsed() > timeout {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    // ---- information for the pages

    /// Areas and tracks of an SACD ISO.
    pub fn probe_iso(&self, path: &Path) -> Result<DiscInfo, String> {
        engine::iso::probe(path).map_err(|e| e.to_string())
    }

    /// Starts the MusicBrainz lookup of a loaded ISO on a background thread; `Event::Lookup` tells how it goes.
    /// The copy of this disc uses the result. Calling it again for the same disc changes nothing.
    pub fn lookup_iso(&self, path: &Path) {
        self.start_lookup(engine::lookup::Source::Iso(path.to_path_buf()));
    }

    /// The same for a disc in a PS3.
    pub fn lookup_ps3(&self, host: &str, port: u16) {
        if ps3::check_address(host, port).is_err() {
            return; // the listing already said why
        }
        self.start_lookup(engine::lookup::Source::Ps3(host.to_string(), port));
    }

    fn start_lookup(&self, source: engine::lookup::Source) {
        let core = self.clone();
        engine::lookup::start(source, move |i| core.emit(Event::Lookup(i)));
    }

    /// Ignores the lookup of a disc (the user turned it off).
    pub fn lookup_cancel(&self, key: &str) {
        engine::lookup::cancel(key);
    }

    /// Plays a track of an ISO on the default audio output, in place of the one that plays. Returns at once;
    /// `Event::Play` with this `request` tells how it goes. Mono and stereo only.
    pub fn play_iso(&self, request: u64, path: &Path, area: AreaChoice, track: u32) {
        self.play(request, Disc::Iso(path.to_path_buf()), area, track);
    }

    /// The same for the disc in a PS3. The PS3 serves one client at a time: nothing else reaches it until the track
    /// ends or is stopped.
    pub fn play_ps3(&self, request: u64, host: &str, port: u16, area: AreaChoice, track: u32) {
        self.play(request, Disc::Ps3(host.to_string(), port), area, track);
    }

    fn play(&self, request: u64, disc: Disc, area: AreaChoice, track: u32) {
        let core = self.clone();
        let tell = move |state| core.emit(Event::Play(PlayNews { request, state }));
        self.inner.player.start(disc, area, track, tell);
    }

    /// Ends the sound soon after; there is no news of it.
    pub fn stop_playing(&self) {
        self.inner.player.stop();
    }

    /// The output files given out so far, to look ahead without giving out more.
    fn names(&self) -> Names {
        lock(&self.inner.st).names.clone()
    }

    /// How many of the files the jobs would write are there already. Waits for a running lookup of a disc,
    /// since the lookup decides the names.
    pub fn check_existing(&self, specs: &[JobSpec]) -> Result<ExistingCheck, String> {
        let mut names = self.names();
        let mut paths: Vec<PathBuf> = Vec::new();
        for s in specs {
            match s {
                JobSpec::Convert(_) | JobSpec::Upsample(_) => paths.extend(names.take(s)),
                JobSpec::DiscIso(i) => paths.extend(engine::iso::plan(i).map_err(|e| e.to_string())?),
                JobSpec::DiscPs3(p) => paths.extend(engine::ps3::plan(p).map_err(|e| e.to_string())?),
                _ => {}
            }
        }
        Ok(ExistingCheck {
            total: paths.len(),
            existing: paths.iter().filter(|p| p.exists()).count(),
            folder: engine::disc::common_folder(paths.iter().map(PathBuf::as_path))
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
        })
    }

    /// Output size, working time and free disk space for conversions and upsamplings that go to one folder, from
    /// the headers of the inputs. A job that would skip its file (`Existing::Skip`) counts as nothing.
    pub fn estimate(&self, specs: &[JobSpec]) -> Estimate {
        let speed = *lock(&self.inner.speed);
        estimate::queue(specs, self.names(), speed)
    }

    /// Disk space and time for jobs that are about to be submitted, in words. Reads only the headers. Conversions
    /// are checked; other kinds of job are not, and give an empty text. Each conversion checks the disk again when
    /// its turn comes, since the ones before it have used some. A job that would skip its file (`Existing::Skip`)
    /// needs nothing and cannot fail for its size: it is left out, and the text says how many there are.
    pub fn check_start(&self, specs: &[JobSpec]) -> StartCheck {
        let (mut needs, mut skipped, mut names) = (Vec::new(), 0, self.names());
        let (mut time, mut free) = (Some(0.0), None);
        for s in specs {
            let JobSpec::Convert(c) = s else { continue };
            let output = names.take(s);
            if c.existing == Existing::Skip && output.is_some_and(|p| p.exists()) {
                skipped += 1;
                continue;
            }
            let need = engine::space::convert_need(c);
            if let Some(n) = &need {
                let speed = lock(&self.inner.st).speed.get(&speed_key(c)).copied();
                time = time.zip(speed).map(|(t, v)| t + n.audio_secs / v);
            }
            if free.is_none() {
                free = engine::space::free_bytes(&c.out_dir);
            }
            needs.push(need);
        }
        let mut check = engine::space::check_list(&needs, free, time);
        engine::space::add_skipped(&mut check.text, skipped);
        check
    }

    /// Whether the PS3 backend is usable and whether `host:port` answers.
    pub fn ps3_status(&self, host: &str, port: u16) -> Ps3Status {
        let tool = self.inner.ps3.status();
        match ps3::check_reachable(host, port) {
            Ok(()) => Ps3Status {
                reachable: true,
                message: format!("{host}:{port} answers"),
                tool,
            },
            Err(m) => Ps3Status {
                reachable: false,
                message: m,
                tool,
            },
        }
    }

    /// Lists the disc in a PS3 (areas and tracks), through the Rust SACD Ripper client.
    pub fn probe_ps3(&self, host: &str, port: u16) -> Result<DiscInfo, String> {
        ps3::check_address(host, port)?;
        self.inner.ps3.probe(host, port).map_err(|e| e.to_string())
    }

    pub fn ps3_tool(&self) -> ToolStatus {
        self.inner.ps3.status()
    }

    /// The DSD converters installed on this computer. It starts each one and waits a few seconds at most: call it off
    /// the UI thread.
    pub fn find_converters(&self) -> ConverterSearch {
        converters::search(&converters::ThisMachine, converters::Limits::default())
    }

    /// The installed sacdfs, whether it is new enough, and its options. It starts it and waits some seconds at most: call it off the UI
    /// thread.
    pub fn find_sacdfs(&self) -> SacdfsSearch {
        sacdfs::search(&converters::ThisMachine, sacdfs::VERSION_LIMIT)
    }

    /// What is mounted at login; `None` when nothing is. See [`LoginEntry`].
    pub fn login_mount(&self) -> Result<Option<MountSpec>, String> {
        let entry = LoginEntry::of_user().ok_or(NO_LOGIN)?;
        entry.read().map_err(|e| e.to_string())
    }

    /// Mounts this at each login from the next one on, or nothing any more. Returns what is set now.
    pub fn set_login_mount(&self, spec: Option<&MountSpec>) -> Result<Option<MountSpec>, String> {
        let entry = LoginEntry::of_user().ok_or(NO_LOGIN)?;
        let done = match spec {
            Some(spec) => entry.write(spec),
            None => entry.remove(),
        };
        done.and_then(|()| entry.read()).map_err(|e| e.to_string())
    }

    pub fn measure_status(&self) -> MeasureStatus {
        engine::measure::status()
    }
}

/// The time left at the pace so far; empty in the first seconds, when it would jump about.
fn left_words(elapsed_ms: u64, pct: f64) -> String {
    if elapsed_ms < 2000 || pct < 3.0 || pct >= 100.0 {
        return String::new();
    }
    let left = elapsed_ms as f64 / 1000.0 * (100.0 - pct) / pct;
    format!("about {} left", engine::space::time_words(left))
}

/// Sets the final state of a job and adds its result; the caller holds the state lock and sends the events after it.
fn end(rec: &mut Rec, results: &mut Vec<JobResult>, r: Result<EngineOutput, EngineError>) -> (Job, JobResult) {
    let dur = rec.started.map_or(0, |s| s.elapsed().as_millis() as u64);
    let (state, outcome, out) = match r {
        Ok(o) => (JobState::Done, Outcome::Done, o),
        Err(EngineError::Cancelled) => (JobState::Cancelled, Outcome::Cancelled, EngineOutput::default()),
        Err(EngineError::Failed(m)) => {
            let m = crate::words::plain_error(&m);
            (
                JobState::Failed,
                Outcome::Failed(m.clone()),
                EngineOutput {
                    detail: m,
                    ..Default::default()
                },
            )
        }
    };
    rec.job.state = state;
    rec.job.elapsed_ms = dur;
    rec.job.left.clear();
    if state == JobState::Done {
        rec.job.pct = 100.0;
    }
    if let Outcome::Failed(m) = &outcome {
        rec.job.message = m.clone();
    }
    let outputs: Vec<String> = out.outputs.iter().map(|p| p.display().to_string()).collect();
    let result = JobResult {
        id: rec.job.id,
        kind: rec.job.kind,
        name: rec.job.name.clone(),
        input: rec.job.input.clone(),
        preset: rec.job.preset.clone(),
        output: if outputs.len() == 1 {
            outputs[0].clone()
        } else {
            rec.job.spec.out_dir().display().to_string()
        },
        outputs,
        out_dir: out_dir_of(&rec.job.spec, &out.outputs, out.data.as_ref()),
        duration_ms: dur,
        outcome,
        detail: out.detail,
        data: out.data,
    };
    results.push(result.clone());
    (rec.job.clone(), result)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn out_dir_of(spec: &JobSpec, outputs: &[PathBuf], data: Option<&serde_json::Value>) -> String {
    if let Some(f) = data
        .and_then(|d| d.get("folder"))
        .and_then(|f| f.as_str())
        .filter(|f| !f.is_empty())
    {
        return f.to_string();
    }
    match outputs.first().and_then(|p| p.parent()) {
        Some(d) if matches!(spec, JobSpec::Convert(_) | JobSpec::Upsample(_)) => d.display().to_string(),
        _ => spec.out_dir().display().to_string(),
    }
}

fn run_engine(spec: &JobSpec, ctx: &Ctx, ps3: &dyn Ps3Backend) -> Result<EngineOutput, EngineError> {
    match spec {
        JobSpec::Convert(s) => engine::convert::run(s, ctx),
        JobSpec::Upsample(s) => engine::upsample::run(s, ctx),
        JobSpec::DiscIso(s) => engine::iso::run(s, ctx),
        JobSpec::DiscPs3(s) => {
            ps3::check_address(&s.host, s.port).map_err(EngineError::Failed)?;
            ps3.copy(s, ctx)
        }
        JobSpec::Measure(s) => engine::measure::run(s, ctx),
        JobSpec::Analyse(s) => engine::analyse::run(s, ctx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_measuring_the_work_does_not_stop_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let signal = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/test-stereo-dsd64-1khz.dsf");
        let (core, _rx) = Core::new();
        let submit = |name: &str| {
            let input = dir.path().join(name);
            std::fs::copy(&signal, &input).unwrap();
            core.submit(JobSpec::Convert(ConvertSpec {
                input,
                out_dir: dir.path().join("out"),
                rate_hz: 88_200,
                format: PcmFormat::Wav,
                bits: 24,
                existing: Existing::Skip,
                low_pass: LowPass::Auto,
                gain_db: 0,
            }))
        };
        // one job at a time: the second starts only when the first has ended
        let first = submit(estimate::PANICS);
        let second = submit("good.dsf");
        for id in [first, second] {
            let j = core.wait(id, Duration::from_secs(300)).expect("the job ends");
            assert_eq!(j.state, JobState::Done, "{}", j.message);
        }
    }

    #[test]
    fn the_time_left_follows_the_pace() {
        assert_eq!(left_words(60_000, 25.0), "about 3 min left");
        assert_eq!(left_words(500, 25.0), "");
        assert_eq!(left_words(60_000, 1.0), "");
        assert_eq!(left_words(60_000, 100.0), "");
    }

    /// A disc copy that is only a wait. Port 1 ends when `first_ends` is set; every other port works until it is
    /// cancelled, so an engine that never hears of its cancel keeps this backend in use.
    #[derive(Default)]
    struct Waits {
        first_ends: AtomicBool,
        working: AtomicUsize,
    }

    impl Ps3Backend for Waits {
        fn status(&self) -> ToolStatus {
            SacdPs3.status()
        }
        fn probe(&self, _: &str, _: u16) -> Result<DiscInfo, EngineError> {
            Err(EngineError::failed("no disc"))
        }
        fn copy(&self, spec: &Ps3Spec, ctx: &Ctx) -> Result<EngineOutput, EngineError> {
            self.working.fetch_add(1, Ordering::SeqCst);
            let first = spec.port == 1;
            while !(ctx.is_cancelled() || first && self.first_ends.load(Ordering::SeqCst)) {
                std::thread::yield_now();
            }
            self.working.fetch_sub(1, Ordering::SeqCst);
            if first {
                Ok(EngineOutput::default())
            } else {
                Err(EngineError::Cancelled)
            }
        }
    }

    fn copy_job(port: u16) -> JobSpec {
        JobSpec::DiscPs3(Ps3Spec {
            host: "ps3".into(),
            port,
            out_dir: PathBuf::from("unused"),
            container: Default::default(),
            area: None,
            tracks: Vec::new(),
            lookup: false,
            existing: Default::default(),
        })
    }

    fn until(what: &str, round: u32, cond: impl Fn() -> bool) {
        let t0 = Instant::now();
        while !cond() {
            assert!(t0.elapsed() < Duration::from_secs(20), "round {round}: {what}");
            std::thread::yield_now();
        }
    }

    /// The second job is cancelled around the moment the end of the first one starts it.
    #[test]
    fn a_job_cancelled_while_it_starts_does_not_run_on() {
        for round in 0..5000u32 {
            let backend = Arc::new(Waits::default());
            let (core, rx) = Core::with_ps3_backend(backend.clone());
            core.submit(copy_job(1));
            let second = core.submit(copy_job(2));
            until("the first job did not start", round, || backend.working.load(Ordering::SeqCst) == 1);

            backend.first_ends.store(true, Ordering::SeqCst);
            // sweep the cancel over the time the worker needs to end one job and start the next
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_nanos(u64::from(round % 100) * 250) {
                std::hint::spin_loop();
            }
            core.cancel(second);

            until("a job did not end", round, || core.jobs().iter().all(|j| j.state.is_finished()));
            assert_eq!(
                backend.working.load(Ordering::SeqCst),
                0,
                "round {round}: an engine works after its job ended"
            );
            assert_eq!(core.job(second).unwrap().state, JobState::Cancelled);
            assert_eq!(core.results().iter().filter(|r| r.id == second).count(), 1);
            // An engine that had not begun yet above holds the backend: it must end too.
            drop((core, rx));
            until("an engine runs on after its job was cancelled", round, || {
                Arc::strong_count(&backend) == 1
            });
        }
    }
}
