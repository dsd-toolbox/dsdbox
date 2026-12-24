//! The runs the user can come back to: every finished job with its settings and result, kept in one file until the
//! user removes it.
//!
//! The file has one JSON object per line. A finished job adds a line; every other change writes the file anew. Lines
//! this version cannot read are left as they are. The file names the user's music, so only the user can read it.
//! Removing a run never touches the files the job made.

use crate::model::{Job, JobResult, JobSpec};
use crate::settings::write_private;
use dsdbox_sacd::text::clean_text;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many runs without a name the user can choose to keep; 0 is all of them.
pub const KEEP_CHOICES: [u32; 4] = [50, 200, 1000, 0];

/// The longest name, in characters.
const MAX_NAME: usize = 80;

const UNKNOWN: &str = "This run is not in the list any more.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Prefs {
    keep: u32,
    /// The first-steps text has been shown.
    #[serde(default)]
    welcomed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            keep: KEEP_CHOICES[0],
            welcomed: false,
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

    fn over(&self) -> usize {
        match self.prefs.keep {
            0 => 0,
            n => self.runs.iter().filter(|r| r.name.is_empty()).count().saturating_sub(n as usize),
        }
    }
}

struct State {
    kept: Kept,
    next_id: u64,
    /// The file has all of `kept` and ends with a whole line, so a run can be added at its end.
    in_step: bool,
    problem: String,
}

/// The kept runs. Every change is saved at once; the calls read and write a file, so keep them off the UI thread.
pub struct RunHistory {
    /// `None`: the file is there but cannot be read. It is left alone, and the runs are kept until the app ends.
    file: Option<PathBuf>,
    st: Mutex<State>,
}

impl RunHistory {
    /// `file`: usually [`crate::settings::runs_path`]. It always opens; [`RunList::problem`] says what is wrong.
    pub fn open(file: PathBuf) -> RunHistory {
        let (kept, in_step, problem, file) = match std::fs::read(&file) {
            Ok(b) => (Kept::parse(&b), b.ends_with(b"\n"), String::new(), Some(file)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Kept::default(), false, String::new(), Some(file)),
            Err(e) => {
                let why = format!("The saved runs cannot be read ({e}). New runs stay in this list only until you quit.");
                (Kept::default(), false, why, None)
            }
        };
        let next_id = kept.runs.iter().map(|r| r.id).max().unwrap_or(0).saturating_add(1);
        RunHistory {
            file,
            st: Mutex::new(State {
                kept,
                next_id,
                in_step,
                problem,
            }),
        }
    }

    fn locked(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self, kept: &Kept) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        kept.bytes()
            .map_err(std::io::Error::from)
            .and_then(|b| write_private(file, &b))
            .map_err(|e| format!("The list of runs could not be saved: {e}"))
    }

    /// Changes the list and saves it. When that fails the list stays as it was.
    fn change<T>(&self, f: impl FnOnce(&mut Kept) -> Result<T, String>) -> Result<T, String> {
        let mut st = self.locked();
        let mut kept = st.kept.clone();
        let r = f(&mut kept)?;
        self.write(&kept)?;
        st.kept = kept;
        st.in_step = true;
        if self.file.is_some() {
            st.problem.clear();
        }
        Ok(r)
    }

    /// Keeps a finished job. When it cannot be saved it is in the list until the app ends, and the list says so.
    pub fn add(&self, job: &Job, result: &JobResult) {
        let mut st = self.locked();
        let run = Run {
            id: st.next_id,
            name: String::new(),
            ended: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            spec: job.spec.clone(),
            result: result.clone(),
        };
        st.next_id = st.next_id.saturating_add(1);
        st.kept.runs.push(run);
        // A line at the end is enough, unless the file is new, has gone or ends in half a line.
        let saved = if st.in_step && self.append(&st.kept).is_ok() {
            Ok(())
        } else {
            self.write(&st.kept)
        };
        st.in_step = saved.is_ok();
        if self.file.is_some() {
            st.problem = saved
                .err()
                .map_or_else(String::new, |e| format!("{e}. New runs stay in this list only until you quit."));
        }
    }

    /// Adds the newest run to the file.
    fn append(&self, kept: &Kept) -> std::io::Result<()> {
        let (Some(file), Some(run)) = (&self.file, kept.runs.last()) else {
            return Ok(());
        };
        let mut line = serde_json::to_vec(run)?;
        line.push(b'\n');
        std::fs::OpenOptions::new().append(true).open(file)?.write_all(&line)
    }

    pub fn list(&self) -> RunList {
        let st = self.locked();
        let (keep, over) = (st.kept.prefs.keep, st.kept.over());
        let mut runs = st.kept.runs.clone();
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
            welcomed: st.kept.prefs.welcomed,
        }
    }

    /// The settings and the output file of every run that wrote one file, oldest first.
    pub(crate) fn files(&self) -> Vec<(JobSpec, PathBuf)> {
        let st = self.locked();
        let one = |r: &Run| match r.result.outputs.as_slice() {
            [file] => Some((r.spec.clone(), PathBuf::from(file))),
            _ => None,
        };
        st.kept.runs.iter().filter_map(one).collect()
    }

    /// One run with everything it has.
    pub fn get(&self, id: u64) -> Result<Run, String> {
        self.locked()
            .kept
            .runs
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or_else(|| UNKNOWN.into())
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
