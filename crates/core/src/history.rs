//! The runs the user can come back to: every finished job with its settings and result, kept in one file until the
//! user removes it.
//!
//! The file has one JSON object per line. A finished job adds a line; every other change writes the file anew. Lines
//! this version cannot read are left as they are. The file names the user's music, so only the user can read it.
//! Removing a run never touches the files the job made.
//!
//! The desktop app and the terminal app may be open at the same time. So every call reads the file again, and a change is
//! made under a lock on `runs.lock` beside it (the list itself is replaced by a change, so a lock on it would not hold).

use crate::model::{Job, JobResult, JobSpec};
use crate::settings::write_private;
use dsdbox_sacd::text::clean_text;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How many runs without a name the user can choose to keep; 0 is all of them.
pub const KEEP_CHOICES: [u32; 4] = [50, 200, 1000, 0];

/// The longest name, in characters.
const MAX_NAME: usize = 80;

/// Runs that are not in the file have numbers from here on (a web page can still hold them exactly). A run gets its real
/// number when it is saved, so a number never means one run here and another one in the file.
const UNSAVED: u64 = 1 << 52;

/// How long to wait for another program that is changing the list; it needs milliseconds.
const LOCK_WAIT: Duration = Duration::from_secs(5);

const UNKNOWN: &str = "This run is not in the list any more.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Prefs {
    keep: u32,
    /// The first-steps text has been shown.
    #[serde(default)]
    welcomed: bool,
    /// No run had this number or a higher one when the file was last written anew.
    #[serde(default)]
    next_id: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            keep: KEEP_CHOICES[0],
            welcomed: false,
            next_id: 0,
        }
    }
}

/// One finished job.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: u64,
    /// Given by the user; empty until then.
    #[serde(default)]
    pub name: String,
    /// When it ended, in seconds since 1970 (UTC).
    pub ended: u64,
    /// The settings, to run it again.
    pub spec: JobSpec,
    /// Its `id` is the job's number in the session it ran in, not the run's.
    pub result: JobResult,
}

/// What the Results page shows.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunList {
    /// Newest first, without `result.data`: [`RunHistory::get`] has it.
    pub runs: Vec<Run>,
    pub keep: u32,
    pub choices: Vec<u32>,
    /// How many runs without a name there are above `keep`. They stay until the user has them removed.
    pub over: usize,
    /// The same in words; empty when there are none.
    pub over_text: String,
    /// Why the list cannot be saved; empty when it can.
    pub problem: String,
    pub welcomed: bool,
}

#[derive(Clone, Default)]
struct Kept {
    prefs: Prefs,
    /// Oldest first.
    runs: Vec<Run>,
    /// Lines that could not be read.
    other: Vec<Vec<u8>>,
}

impl Kept {
    fn parse(bytes: &[u8]) -> Kept {
        let mut k = Kept::default();
        for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            if let Ok(r) = serde_json::from_slice::<Run>(line) {
                k.runs.push(r);
            } else if let Ok(p) = serde_json::from_slice::<Prefs>(line) {
                k.prefs = p;
            } else {
                k.other.push(line.to_vec());
            }
        }
        k
    }

    fn bytes(&self) -> serde_json::Result<Vec<u8>> {
        let mut out = serde_json::to_vec(&self.prefs)?;
        out.push(b'\n');
        for l in &self.other {
            out.extend_from_slice(l);
            out.push(b'\n');
        }
        for r in &self.runs {
            serde_json::to_writer(&mut out, r)?;
            out.push(b'\n');
        }
        Ok(out)
    }

    /// The number for the next run. A number is not used again when its run is removed: another program may show it still.
    fn next_id(&self) -> u64 {
        let last = self.runs.iter().map(|r| r.id).filter(|id| *id < UNSAVED).max().unwrap_or(0);
        self.prefs.next_id.max(last + 1)
    }

    fn over(&self) -> usize {
        match self.prefs.keep {
            0 => 0,
            n => self.runs.iter().filter(|r| r.name.is_empty()).count().saturating_sub(n as usize),
        }
    }
}

#[derive(Default)]
struct State {
    /// What the file had when it was last read or written; no runs while it cannot be read.
    kept: Kept,
    /// Runs that could not be saved, oldest first. The next change that can be saved takes them along.
    unsaved: Vec<Run>,
    /// How many runs have been in `unsaved` so far.
    unsaved_count: u64,
    problem: String,
}

impl State {
    /// The list as the user sees it.
    fn all(&self) -> Kept {
        let mut k = self.kept.clone();
        k.runs.extend(self.unsaved.iter().cloned());
        k
    }
}

/// Keeps other programs from changing the list until it is dropped.
struct ListLock(File);

impl Drop for ListLock {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.0);
    }
}

/// `Ok(None)`: this folder has no locks (some network drives) or cannot be written to. The change then goes ahead
/// without one; when nothing can be written there, writing the list says so.
fn lock_list(list: &Path) -> Result<Option<ListLock>, String> {
    let open = || {
        std::fs::create_dir_all(list.parent().unwrap_or(Path::new(".")))?;
        let mut o = std::fs::OpenOptions::new();
        o.create(true).truncate(false).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600); // another user who can open it could hold the lock
        }
        o.open(list.with_extension("lock"))
    };
    let Ok(f) = open() else { return Ok(None) };
    let t0 = Instant::now();
    loop {
        match fs4::FileExt::try_lock(&f) {
            Ok(()) => return Ok(Some(ListLock(f))),
            Err(fs4::TryLockError::Error(_)) => return Ok(None),
            Err(fs4::TryLockError::WouldBlock) if t0.elapsed() < LOCK_WAIT => std::thread::sleep(Duration::from_millis(5)),
            Err(fs4::TryLockError::WouldBlock) => {
                return Err("The list of runs could not be saved: another dsdbox is using it".into());
            }
        }
    }
}

fn until_you_quit(why: &str) -> String {
    format!("{why}. New runs stay in this list only until you quit.")
}

/// The kept runs. Every change is saved at once; the calls read and write a file, so keep them off the UI thread.
pub struct RunHistory {
    /// `None`: the list is only in memory.
    file: Option<PathBuf>,
    st: Mutex<State>,
}

impl RunHistory {
    /// `file`: usually [`crate::settings::runs_path`]. It always opens; [`RunList::problem`] says what is wrong.
    pub fn open(file: PathBuf) -> RunHistory {
        RunHistory {
            file: Some(file),
            st: Mutex::default(),
        }
    }

    /// A list that is never saved, for a simulation and for tests.
    pub fn in_memory() -> RunHistory {
        RunHistory {
            file: None,
            st: Mutex::default(),
        }
    }

    fn locked(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_file(&self) -> Result<Option<ListLock>, String> {
        self.file.as_deref().map_or(Ok(None), lock_list)
    }

    /// Reads the file again: another program may have changed it. `Ok(true)` when it ends with a whole line, so that a
    /// run can be added at its end. A file that cannot be read is left alone.
    fn fresh(&self, st: &mut State) -> Result<bool, String> {
        let Some(file) = &self.file else { return Ok(false) };
        let whole = match std::fs::read(file) {
            Ok(b) => {
                st.kept = Kept::parse(&b);
                b.ends_with(b"\n")
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                st.kept = Kept::default();
                false
            }
            Err(e) => {
                st.kept.runs.clear();
                st.kept.other.clear();
                let why = format!("The saved runs cannot be read ({e})");
                st.problem = until_you_quit(&why);
                return Err(why);
            }
        };
        if st.unsaved.is_empty() {
            st.problem.clear();
        }
        Ok(whole)
    }

    fn write(&self, kept: &Kept) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        kept.bytes()
            .map_err(std::io::Error::from)
            .and_then(|b| write_private(file, &b))
            .map_err(|e| format!("The list of runs could not be saved: {e}"))
    }

    /// Changes the list as it was just read, with the runs that wait to be saved, and writes the file anew. When that
    /// fails the list stays as it was.
    fn rewrite<T>(&self, st: &mut State, f: impl FnOnce(&mut Kept) -> Result<T, String>) -> Result<T, String> {
        let mut next = st.kept.next_id();
        let mut kept = st.all();
        let r = f(&mut kept)?;
        for run in kept.runs.iter_mut().filter(|r| r.id >= UNSAVED) {
            run.id = next;
            next += 1;
        }
        kept.prefs.next_id = next;
        self.write(&kept)?;
        st.kept = kept;
        st.unsaved.clear();
        st.problem.clear();
        Ok(r)
    }

    fn change<T>(&self, f: impl FnOnce(&mut Kept) -> Result<T, String>) -> Result<T, String> {
        let mut st = self.locked();
        let _lock = self.lock_file()?;
        if self.fresh(&mut st).is_ok() {
            return self.rewrite(&mut st, f);
        }
        // The file is left alone; what is in memory can still be changed.
        let mut mine = st.all();
        let r = f(&mut mine)?;
        st.kept.prefs = mine.prefs;
        st.unsaved = mine.runs;
        Ok(r)
    }

    /// Keeps a finished job. When it cannot be saved it is in the list until the app ends, and the list says so.
    pub fn add(&self, job: &Job, result: &JobResult) {
        let mut st = self.locked();
        let run = Run {
            id: UNSAVED + st.unsaved_count,
            name: String::new(),
            ended: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            spec: job.spec.clone(),
            result: result.clone(),
        };
        if let Err(why) = self.save(&mut st, run.clone()) {
            st.unsaved.push(run);
            st.unsaved_count += 1;
            st.problem = until_you_quit(&why);
        }
    }

    fn save(&self, st: &mut State, mut run: Run) -> Result<(), String> {
        let _lock = self.lock_file()?;
        // A line at the end is enough, unless the file is new or ends in half a line, or other runs wait to be saved.
        if self.fresh(st)? && st.unsaved.is_empty() {
            run.id = st.kept.next_id();
            if self.append(&run).is_ok() {
                st.kept.runs.push(run);
                return Ok(());
            }
            run.id = UNSAVED;
        }
        self.rewrite(st, |k| {
            k.runs.push(run);
            Ok(())
        })
    }

    /// Adds a run at the end of the file.
    fn append(&self, run: &Run) -> std::io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        let mut line = serde_json::to_vec(run)?;
        line.push(b'\n');
        std::fs::OpenOptions::new().append(true).open(file)?.write_all(&line)
    }

    pub fn list(&self) -> RunList {
        let mut st = self.locked();
        let _ = self.fresh(&mut st); // `problem` says what is wrong
        let all = st.all();
        let (keep, over) = (all.prefs.keep, all.over());
        let mut runs = all.runs;
        runs.reverse();
        for r in &mut runs {
            r.result.data = None;
        }
        RunList {
            runs,
            keep,
            choices: KEEP_CHOICES.to_vec(),
            over,
            over_text: over_text(over, keep),
            problem: st.problem.clone(),
            welcomed: all.prefs.welcomed,
        }
    }

    /// The settings and the output file of every run that wrote one file, oldest first.
    pub(crate) fn files(&self) -> Vec<(JobSpec, PathBuf)> {
        let mut st = self.locked();
        let _ = self.fresh(&mut st); // opening the list does not read it
        let one = |r: &Run| match r.result.outputs.as_slice() {
            [file] => Some((r.spec.clone(), PathBuf::from(file))),
            _ => None,
        };
        st.kept.runs.iter().filter_map(one).collect()
    }

    /// One run with everything it has.
    pub fn get(&self, id: u64) -> Result<Run, String> {
        let mut st = self.locked();
        let _ = self.fresh(&mut st);
        let run = st.kept.runs.iter().chain(&st.unsaved).find(|r| r.id == id);
        run.cloned().ok_or_else(|| UNKNOWN.into())
    }

    /// Names a run; an empty name takes the name away. Returns the name as it was stored.
    pub fn rename(&self, id: u64, name: &str) -> Result<String, String> {
        let name: String = clean_text(name).chars().take(MAX_NAME).collect();
        let name = name.trim_end().to_string();
        self.change(|k| {
            let r = k.runs.iter_mut().find(|r| r.id == id).ok_or(UNKNOWN)?;
            r.name.clone_from(&name);
            Ok(name)
        })
    }

    /// Removes a run from the list. Its files stay.
    pub fn remove(&self, id: u64) -> Result<(), String> {
        self.change(|k| {
            let n = k.runs.len();
            k.runs.retain(|r| r.id != id);
            if k.runs.len() == n {
                return Err(UNKNOWN.into());
            }
            Ok(())
        })
    }

    /// Chooses how many runs without a name to keep. Nothing is removed by this: see [`RunHistory::remove_oldest`].
    pub fn set_keep(&self, keep: u32) -> Result<(), String> {
        if !KEEP_CHOICES.contains(&keep) {
            return Err("This number of runs is not one of the choices.".into());
        }
        self.change(|k| {
            k.prefs.keep = keep;
            Ok(())
        })
    }

    /// Removes the oldest runs without a name: as many as the user agreed to, and never more than there are above the
    /// limit. Their files stay. Returns how many were removed.
    pub fn remove_oldest(&self, agreed: usize) -> Result<usize, String> {
        self.change(|k| {
            let n = agreed.min(k.over());
            let mut left = n;
            k.runs.retain(|r| {
                let go = left > 0 && r.name.is_empty();
                left -= usize::from(go);
                !go
            });
            Ok(n)
        })
    }

    /// The first-steps text has been shown; it does not come up by itself again.
    pub fn set_welcomed(&self) -> Result<(), String> {
        self.change(|k| {
            k.prefs.welcomed = true;
            Ok(())
        })
    }
}

fn over_text(over: usize, keep: u32) -> String {
    if over == 0 {
        return String::new();
    }
    let runs = if over == 1 { "run" } else { "runs" };
    format!(
        "There {} {over} more {runs} without a name than the {keep} you chose to keep. Nothing is removed until you say so.",
        if over == 1 { "is" } else { "are" }
    )
}
