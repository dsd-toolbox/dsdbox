//! Page and queue state, no UI types. Work is done by an `Engine` (see engine.rs); the model submits jobs,
//! applies the events that come back, and never blocks.

use crate::engine::*;
use crate::runs::{self, Again, Runs, RunsCall};
use crate::upsample::{self, Key, Settings};
use dsdbox_app::copy::{self, AreaView, Choice, Effect, Intent, Reply, SourceKind, TrackView, ViewModel};
pub use dsdbox_core::JobState as State;
use dsdbox_core::{AreaChoice, Estimate, Existing, FileEstimate, JobSpec, Run};
use std::path::Path;

pub const PAGES: [Page; 5] = [Page::Disc, Page::Convert, Page::Upsample, Page::Measure, Page::Results];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Disc,
    Convert,
    Upsample,
    Results,
    Measure,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Disc => "Copy a disc",
            Page::Convert => "Convert",
            Page::Upsample => "Upsample",
            Page::Results => "Results",
            Page::Measure => "Measure",
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Disc => "Read a disc image, or a disc in a PS3 over the network.",
            Page::Convert => "Turn DSF and DFF files into PCM.",
            Page::Upsample => "Raise DSD or PCM files to a higher DSD rate, or turn DSD64 into PCM.",
            Page::Results => "Every finished job, kept until you remove it.",
            Page::Measure => "Check what a converter does to your files.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub pct: f64,
    pub state: State,
    pub elapsed_ms: u64,
    pub err: Option<String>,
    pub out: Option<String>,
    pub job: Option<JobId>,
    /// The preset the file was started with; until then it is the page's.
    pub preset: Option<String>,
    /// Limited and clipped samples of a finished file, in words.
    pub counts: Option<String>,
}

pub struct Queue {
    pub files: Vec<Item>,
    pub presets: Vec<String>,
    pub preset: usize,
    pub running: bool,
    pub kind: &'static str,
}

impl Queue {
    fn new(kind: &'static str, presets: Vec<String>) -> Self {
        Queue {
            files: vec![],
            presets,
            preset: 0,
            running: false,
            kind,
        }
    }
    pub fn preset_name(&self) -> &str {
        &self.presets[self.preset]
    }
    pub fn cycle_preset(&mut self, delta: i32) {
        let n = self.presets.len() as i32;
        self.preset = ((self.preset as i32 + delta).rem_euclid(n)) as usize;
    }
    pub fn has(&self, s: State) -> bool {
        self.files.iter().any(|f| f.state == s)
    }
    pub fn add(&mut self, path: &str) -> Result<(), String> {
        let lower = path.to_lowercase();
        let ext = Path::new(&lower).extension().and_then(|e| e.to_str()).unwrap_or("");
        let known: &[&str] = if self.kind == "Upsample" {
            &upsample::INPUTS
        } else {
            &["dsf", "dff"]
        };
        if !known.contains(&ext) {
            return Err(if self.kind == "Upsample" {
                "only DSF, DFF, WAV, FLAC, AIFF, M4A, MP3, AAC and OGG files"
            } else {
                "only .dsf and .dff files"
            }
            .into());
        }
        if self.files.iter().any(|f| f.path == path) {
            return Err("already in the queue".into());
        }
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(2_800_000);
        let name = Path::new(path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.into());
        self.files.push(Item {
            path: path.into(),
            name,
            size,
            pct: 0.0,
            state: State::Queued,
            elapsed_ms: 0,
            err: None,
            out: None,
            job: None,
            preset: None,
            counts: None,
        });
        Ok(())
    }
    pub fn start(&mut self) {
        if !self.running && self.has(State::Queued) {
            self.running = true;
        }
    }
    pub fn retry(&mut self) {
        for f in &mut self.files {
            if matches!(f.state, State::Failed | State::Cancelled) {
                f.state = State::Queued;
                f.pct = 0.0;
                f.elapsed_ms = 0;
                f.err = None;
                f.preset = None;
            }
        }
    }
    pub fn remove_completed(&mut self) {
        self.files.retain(|f| f.state != State::Done);
    }
    pub fn remove(&mut self, i: usize) {
        if i < self.files.len() && self.files[i].state != State::Running {
            self.files.remove(i);
        }
    }
}

pub struct Measure {
    pub profile: usize,
    pub converter: usize,
    pub pct: Option<f64>,
    pub job: Option<JobId>,
    pub result: Option<MeasureResult>,
    pub err: Option<String>,
}

/// The Copy a disc page: `dsdbox_app::copy` decides, this side keeps the view it draws and the focus.
pub struct Disc {
    state: copy::State,
    /// What `state` looks like now.
    pub view: ViewModel,
    /// The focused row on the page: Source (ISO or PS3), Track, Output, Format, Area, Copy. Up and Down move it;
    /// Enter acts on it.
    pub row: DiscRow,
    /// The marked track, a place in `tracks()`; Space plays it.
    pub track: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiscRow {
    Source,
    /// The list of tracks, when they can be played.
    Track,
    Output,
    Format,
    Area,
    Copy,
}

impl Disc {
    fn new(out_dir: String, listening: bool) -> Self {
        let state = copy::State::new(out_dir.into()).with_listening(listening);
        Disc {
            view: copy::view(&state),
            state,
            row: DiscRow::Source,
            track: 0,
        }
    }
    pub fn ps3(&self) -> bool {
        self.view.sources.iter().any(|c| c.selected && c.value == SourceKind::Ps3)
    }
    pub fn areas(&self) -> &[Choice<AreaChoice>] {
        self.view.disc.as_ref().map_or(&[], |d| &d.area_choices)
    }
    /// The tracks that are shown, each with its area.
    pub fn tracks(&self) -> Vec<(&AreaView, &TrackView)> {
        let shown = self.view.disc.iter().flat_map(|d| &d.shown);
        shown.flat_map(|a| a.tracks.iter().map(move |t| (a, t))).collect()
    }
    /// Some track can be played.
    pub fn listening(&self) -> bool {
        self.tracks().iter().any(|(_, t)| t.play.is_some())
    }
    /// The marked track plays.
    pub fn playing(&self) -> bool {
        let marked = self.tracks().get(self.track).and_then(|(_, t)| t.play.as_ref());
        marked.is_some_and(|p| p.playing)
    }
    /// The rows that are shown now, in order (Track and Area only when there is something to choose).
    pub fn rows(&self) -> Vec<DiscRow> {
        let mut r = vec![DiscRow::Source];
        if self.listening() {
            r.push(DiscRow::Track);
        }
        r.extend([DiscRow::Output, DiscRow::Format]);
        if !self.areas().is_empty() {
            r.push(DiscRow::Area);
        }
        r.push(DiscRow::Copy);
        r
    }
    /// Moves the focus by `d` rows, stopping at the ends. In the list it goes from track to track first.
    pub fn move_row(&mut self, d: i32) {
        if self.row == DiscRow::Track {
            let next = self.track.checked_add_signed(d as isize);
            if let Some(next) = next.filter(|n| *n < self.tracks().len()) {
                self.track = next;
                return;
            }
        }
        let rows = self.rows();
        let i = rows.iter().position(|r| *r == self.row).unwrap_or(0) as i32;
        let j = (i + d).clamp(0, rows.len() as i32 - 1) as usize;
        self.row = rows[j];
    }
}

/// The label of the selected entry; empty when there is none.
pub fn chosen<T>(all: &[Choice<T>]) -> &'static str {
    all.iter().find(|c| c.selected).map_or("", |c| c.label)
}

/// The value `d` places after the selected one, round the ends; `None` when there is nothing to choose.
fn step<T: Copy>(all: &[Choice<T>], d: i32) -> Option<T> {
    let i = all.iter().position(|c| c.selected)? as i32;
    Some(all[(i + d).rem_euclid(all.len() as i32) as usize].value)
}

/// Everything the figures of the waiting Upsample files depend on.
#[derive(Clone, PartialEq, Debug)]
struct EstKey {
    files: Vec<String>,
    preset: usize,
    set: Settings,
    out_dir: String,
    /// A finished job changes the free space and what the core knows about the speed.
    finished: usize,
}

/// The newest question about size and time, and its answer. One question at a time: a change meanwhile is asked
/// about when the answer is there.
#[derive(Default)]
struct Est {
    key: Option<EstKey>,
    pending: bool,
    value: Option<Estimate>,
}

pub struct Model {
    pub engine: Box<dyn Engine>,
    pub page: Page,
    /// The Results page.
    pub runs: Runs,
    /// How many jobs ended well in this session.
    pub finished: usize,
    pub convert: Queue,
    pub upsample: Queue,
    pub upsample_set: Settings,
    est: Est,
    pub measure: Measure,
    pub disc: Disc,
    pub notice: Option<String>,
    pub measure_note: Option<String>,
    pub profiles: Vec<String>,
    pub converters: Vec<String>,
}

impl Model {
    pub fn new(engine: Box<dyn Engine>, out_dir: String) -> Self {
        let mut m = Model {
            page: Page::Disc,
            runs: Runs::default(),
            finished: 0,
            convert: Queue::new("Conversion", engine.convert_presets()),
            upsample: Queue {
                preset: upsample::DEFAULT_PRESET,
                ..Queue::new("Upsample", upsample::PRESETS.iter().map(|p| p.0.to_string()).collect())
            },
            upsample_set: Settings::default(),
            est: Est::default(),
            measure: Measure {
                profile: 0,
                converter: 0,
                pct: None,
                job: None,
                result: None,
                err: None,
            },
            disc: Disc::new(out_dir, engine.can_listen()),
            notice: None,
            measure_note: engine.measure_note(),
            profiles: engine.profiles(),
            converters: engine.converters(),
            engine,
        };
        m.call_runs(RunsCall::List);
        m
    }

    // ---- the Results page

    pub fn call_runs(&mut self, call: RunsCall) {
        self.runs.waiting += 1;
        self.engine.runs(call);
    }
    pub fn cycle_keep(&mut self) {
        if let Some(n) = self.runs.next_keep() {
            self.call_runs(RunsCall::SetKeep(n));
        }
    }

    /// Runs a kept run's job again. First it looks whether the files are there already; then it may have to ask.
    pub fn run_again(&mut self, run: &Run) {
        if self.runs.asking.is_some() {
            return;
        }
        self.runs.asking = Some((runs::title(run).to_string(), run.spec.clone()));
        match &run.spec {
            // these make no music files that could be there already
            JobSpec::Measure(_) | JobSpec::Analyse(_) => self.start_again(Existing::default()),
            spec => self.engine.check_again(spec.clone()),
        }
    }
    /// The answer to the question about existing files; `None` runs nothing.
    pub fn answer_again(&mut self, answer: Option<Existing>) {
        self.runs.question = None;
        match answer {
            Some(e) => self.start_again(e),
            None => self.runs.asking = None,
        }
    }
    fn start_again(&mut self, e: Existing) {
        if let Some((title, spec)) = self.runs.asking.take() {
            let job = self.engine.run_again(runs::with_existing(spec, e));
            self.notice = Some(format!("Started again: {title}"));
            self.runs.again.push(Again { job, title, pct: 0.0 });
        }
    }
    pub fn cancel_again(&mut self) {
        let all = std::mem::take(&mut self.runs.again);
        if !all.is_empty() {
            self.notice = Some("Cancelled".into());
        }
        for a in all {
            self.engine.cancel(a.job);
        }
    }

    pub fn queue(&self, p: Page) -> Option<&Queue> {
        match p {
            Page::Convert => Some(&self.convert),
            Page::Upsample => Some(&self.upsample),
            _ => None,
        }
    }
    pub fn queue_mut(&mut self, p: Page) -> Option<&mut Queue> {
        match p {
            Page::Convert => Some(&mut self.convert),
            Page::Upsample => Some(&mut self.upsample),
            _ => None,
        }
    }

    /// Where every page writes to.
    pub fn out_dir(&self) -> &str {
        &self.disc.view.out_dir
    }
    pub fn set_out_dir(&mut self, dir: String) {
        self.send(Intent::SetOutDir(dir.into()));
    }

    pub fn cycle_preset(&mut self, p: Page, d: i32) {
        if let Some(q) = self.queue_mut(p) {
            q.cycle_preset(d);
        }
        let to = self.upsample_target();
        self.upsample_set.fit(to);
    }
    pub fn upsample_target(&self) -> upsample::Target {
        upsample::target(self.upsample.preset)
    }
    /// Changes one setting of the Upsample page.
    pub fn cycle_setting(&mut self, key: Key, d: i32) {
        let to = self.upsample_target();
        self.upsample_set.cycle(to, key, d);
    }

    /// Starts a queue; an Upsample queue that is known not to fit on the disk is refused.
    pub fn start_queue(&mut self, p: Page) {
        if p == Page::Upsample && !self.upsample.running {
            let short = self.estimate().filter(|e| !e.fits).map(|e| {
                format!(
                    "Not enough disk space: about {} needed, {} free",
                    fmt_size(e.bytes),
                    fmt_size(e.free.unwrap_or(0))
                )
            });
            if short.is_some() {
                self.notice = short;
                self.est.key = None; // ask again: the user may be making room
                return;
            }
        }
        if let Some(q) = self.queue_mut(p) {
            q.start();
        }
    }

    // ---- what the waiting files will take (Upsample page)

    fn est_key(&self) -> EstKey {
        let waiting = self.upsample.files.iter().filter(|f| f.state == State::Queued);
        EstKey {
            files: waiting.map(|f| f.path.clone()).collect(),
            preset: self.upsample.preset,
            set: self.upsample_set,
            out_dir: self.out_dir().into(),
            finished: self.finished,
        }
    }
    /// The page is open, files wait, and the last question was about something else.
    fn est_due(&self) -> bool {
        self.page == Page::Upsample && self.upsample.has(State::Queued) && self.est.key.as_ref() != Some(&self.est_key())
    }
    pub fn estimating(&self) -> bool {
        self.est.pending || self.est_due()
    }
    /// The figures for the waiting files, when they are known for the page as it is now.
    pub fn estimate(&self) -> Option<&Estimate> {
        let e = self.est.value.as_ref()?;
        (!self.est.pending && self.upsample.has(State::Queued) && self.est.key.as_ref() == Some(&self.est_key())).then_some(e)
    }
    /// The figures for the file in this row, when it waits.
    pub fn file_estimate(&self, row: usize) -> Option<&FileEstimate> {
        let files = &self.upsample.files;
        if files.get(row)?.state != State::Queued {
            return None;
        }
        let i = files[..row].iter().filter(|f| f.state == State::Queued).count();
        self.estimate()?.files.get(i)
    }
    #[cfg(test)]
    pub fn set_estimate(&mut self, change: impl FnOnce(&mut Estimate)) {
        change(self.est.value.as_mut().expect("an estimate"));
    }
    fn ask_estimate(&mut self) {
        if self.est.pending || !self.est_due() {
            return;
        }
        let key = self.est_key();
        let job = |input: &String| Job::Upsample {
            input: input.clone(),
            out_dir: key.out_dir.clone(),
            preset: key.preset,
            set: key.set,
        };
        let jobs = key.files.iter().map(job).collect();
        self.est = Est {
            key: Some(key),
            pending: true,
            value: None,
        };
        self.engine.estimate(jobs);
    }

    pub fn cancel_queue(&mut self, p: Page) {
        let mut ids = vec![];
        if let Some(q) = self.queue_mut(p) {
            for f in q.files.iter_mut().filter(|f| f.state == State::Running) {
                f.state = State::Cancelled;
                ids.extend(f.job.take());
            }
            q.running = false;
        }
        for id in ids {
            self.engine.cancel(id);
        }
    }

    // ---- the Copy a disc page

    /// Tells the page's model what the user did, and has the engine do what follows from it.
    pub fn send(&mut self, intent: Intent) {
        let (state, effects) = copy::update(self.disc.state.clone(), intent);
        self.disc.view = copy::view(&state);
        self.disc.state = state;
        if !self.disc.rows().contains(&self.disc.row) {
            self.disc.row = DiscRow::Format; // the Area or the Track row is gone
        }
        self.disc.track = self.disc.track.min(self.disc.tracks().len().saturating_sub(1));
        for effect in effects {
            match effect {
                Effect::Notice(text) => self.notice = Some(text),
                effect => self.engine.run(effect),
            }
        }
    }

    /// Passes on what came back from the engine.
    fn reply(&mut self, reply: Reply) {
        let (loading, copying) = (self.disc.view.loading, self.disc.view.progress.is_some());
        let done = matches!(&reply, Reply::Finished(r) if r.outcome == dsdbox_core::Outcome::Done);
        self.send(Intent::Reply(reply));
        let v = &self.disc.view;
        if loading && !v.loading && v.disc.is_some() {
            // the disc is listed: the next Enter copies
            self.disc.row = DiscRow::Copy;
            self.disc.track = 0;
        }
        if copying && v.progress.is_none() {
            self.finished += usize::from(done);
        }
    }

    /// Reads the chosen ISO again, or connects to the PS3.
    pub fn connect(&mut self) {
        let v = &self.disc.view;
        if v.loading {
            return;
        }
        if self.disc.ps3() {
            let (host, port) = (v.host.clone(), v.port.clone());
            self.send(Intent::Connect { host, port });
        } else if v.iso_path.is_empty() {
            self.notice = Some("Choose an ISO first".into());
        } else {
            let path = v.iso_path.clone().into();
            self.send(Intent::LoadIso(path));
        }
    }
    /// Plays the marked track, or stops it when it plays.
    pub fn play_or_stop(&mut self) {
        let Some((area, t)) = self.disc.tracks().get(self.disc.track).copied() else {
            return;
        };
        let intent = match &t.play {
            Some(p) if p.playing => Intent::Stop,
            Some(p) if p.enabled => Intent::Play {
                area: area.area,
                track: t.number,
            },
            Some(_) => return self.notice = Some("The PS3 is busy with the copy".into()),
            None if self.disc.listening() => return self.notice = Some("Only stereo tracks can be played".into()),
            None => return,
        };
        self.send(intent);
    }
    pub fn cycle_format(&mut self, d: i32) {
        if let Some(f) = step(&self.disc.view.formats, d) {
            self.send(Intent::SetFormat(f));
        }
    }
    pub fn cycle_area(&mut self, d: i32) {
        if let Some(a) = step(self.disc.areas(), d) {
            self.send(Intent::SetArea(a));
        }
    }

    pub fn run_measure(&mut self) {
        if self.measure.job.is_some() {
            return;
        }
        if self.converters.is_empty() {
            self.notice = Some(self.measure_note.clone().unwrap_or_else(|| "No converter to measure".into()));
            return;
        }
        self.measure.result = None;
        self.measure.err = None;
        self.measure.pct = Some(0.0);
        self.measure.job = Some(self.engine.submit(Job::Measure {
            converter: self.measure.converter,
            profile: self.measure.profile,
        }));
    }
    pub fn cancel_measure(&mut self) {
        if let Some(id) = self.measure.job.take() {
            self.engine.cancel(id);
            self.measure.pct = None;
            self.notice = Some("Measurement cancelled".into());
        }
    }

    pub fn measuring(&self) -> bool {
        self.measure.job.is_some()
    }

    fn pump_queues(&mut self) {
        let out = self.out_dir().to_string();
        let set = self.upsample_set;
        for page in [Page::Convert, Page::Upsample] {
            let q = self.queue_mut(page).unwrap();
            if !q.running {
                continue;
            }
            if q.files.iter().any(|f| f.state == State::Running) {
                continue;
            }
            let preset = q.preset;
            match q.files.iter().position(|f| f.state == State::Queued) {
                None => {
                    q.running = false;
                    self.notice = Some(format!("{} queue finished", q.kind));
                }
                Some(i) => {
                    let input = q.files[i].path.clone();
                    let job = if page == Page::Convert {
                        Job::Convert {
                            input,
                            out_dir: out.clone(),
                            preset,
                        }
                    } else {
                        Job::Upsample {
                            input,
                            out_dir: out.clone(),
                            preset,
                            set,
                        }
                    };
                    let id = self.engine.submit(job);
                    let q = self.queue_mut(page).unwrap();
                    let name = q.preset_name().to_string();
                    let f = &mut q.files[i];
                    f.preset = Some(name);
                    f.counts = None;
                    f.state = State::Running;
                    f.job = Some(id);
                    f.pct = 0.0;
                    f.elapsed_ms = 0;
                }
            }
        }
    }

    /// Moves the work on by `dt` ms; true when there was news to show.
    pub fn tick(&mut self, dt: u64) -> bool {
        self.pump_queues();
        self.ask_estimate();
        let news = self.engine.poll(dt);
        let any = !news.is_empty();
        for ev in news {
            self.apply(ev);
        }
        self.pump_queues();
        for q in [&mut self.convert, &mut self.upsample] {
            for f in q.files.iter_mut().filter(|f| f.state == State::Running) {
                f.elapsed_ms += dt;
            }
        }
        any
    }

    fn apply(&mut self, ev: Ev) {
        if matches!(ev, Ev::Finished(..) | Ev::Copy(Reply::Finished(_))) {
            self.call_runs(RunsCall::List); // the core has added the run
        }
        let (id, fin) = match &ev {
            Ev::Copy(r) => return self.reply(r.clone()),
            Ev::Progress(id, p) => {
                let (id, p) = (*id, *p);
                for q in [&mut self.convert, &mut self.upsample] {
                    if let Some(f) = q.files.iter_mut().find(|f| f.job == Some(id)) {
                        f.pct = p;
                    }
                }
                if self.measure.job == Some(id) {
                    self.measure.pct = Some(p);
                }
                if let Some(a) = self.runs.again.iter_mut().find(|a| a.job == id) {
                    a.pct = p;
                }
                return;
            }
            Ev::Runs { list, said } => {
                self.runs.waiting = self.runs.waiting.saturating_sub(1);
                self.runs.take(list.clone(), self.page == Page::Results);
                if said.is_some() {
                    self.notice.clone_from(said);
                }
                return;
            }
            Ev::Checked(Ok(c)) if c.existing > 0 => {
                self.runs.question = Some(copy::existing_prompt(c));
                return;
            }
            Ev::Checked(Ok(_)) => return self.start_again(Existing::default()),
            Ev::Checked(Err(e)) => {
                self.runs.asking = None;
                self.notice = Some(e.clone());
                return;
            }
            Ev::Estimate(e) => {
                self.est.pending = false;
                self.est.value = e.clone();
                return;
            }
            Ev::Finished(id, r) => (*id, r.clone()),
        };
        if let Some(i) = self.runs.again.iter().position(|a| a.job == id) {
            let a = self.runs.again.remove(i);
            self.finished += usize::from(fin.is_ok());
            self.notice = Some(match fin {
                Ok(_) => format!("Finished: {}", a.title),
                Err(e) => format!("{}: {e}", a.title),
            });
            return;
        }
        // queue item?
        for page in [Page::Convert, Page::Upsample] {
            let q = self.queue_mut(page).unwrap();
            if let Some(f) = q.files.iter_mut().find(|f| f.job == Some(id)) {
                f.job = None;
                match fin {
                    Ok(Outcome::File { path: p, counts }) => {
                        f.counts = counts;
                        f.state = State::Done;
                        f.pct = 100.0;
                        f.out = Some(p);
                        self.finished += 1;
                    }
                    Ok(_) => {
                        f.state = State::Failed;
                        f.err = Some("unexpected result".into());
                    }
                    Err(e) => {
                        f.state = State::Failed;
                        f.err = Some(e.clone());
                        self.notice = Some(format!("{}: {}", f.name, e));
                    }
                }
                return;
            }
        }
        if self.measure.job == Some(id) {
            self.measure.job = None;
            self.measure.pct = None;
            match fin {
                Ok(Outcome::Measured(m)) => {
                    self.measure.result = Some(m);
                    self.notice = Some("Measurement finished".into());
                }
                Ok(_) => {}
                Err(e) => {
                    self.notice = Some(e.clone());
                    self.measure.err = Some(e);
                }
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.convert.running
            || self.upsample.running
            || self.disc.view.loading
            || self.disc.view.progress.is_some()
            || self.measure.job.is_some()
            || !self.runs.again.is_empty()
            || (self.runs.asking.is_some() && self.runs.question.is_none())
            || self.estimating()
    }
}

pub fn fmt_size(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1} GB", n as f64 / 1e9)
    } else if n > 1_000_000 {
        format!("{:.1} MB", n as f64 / 1e6)
    } else {
        format!("{} kB", n / 1000)
    }
}

/// A working time in the desktop page's words.
pub fn fmt_long(secs: f64) -> String {
    if secs < 60.0 {
        "less than a minute".into()
    } else if secs < 5400.0 {
        format!("about {} min", (secs / 60.0).round())
    } else {
        format!("about {:.1} h", secs / 3600.0)
    }
}
