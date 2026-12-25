//! The engines: one module per kind of job. Each `run` blocks the calling worker thread,
//! reports through a [`Ctx`] and stops soon after the cancel flag is set.

pub mod analyse;
pub mod convert;
pub mod disc;
pub mod estimate;
pub mod flac;
pub mod iso;
#[allow(unsafe_code)]
mod libflac;
#[cfg(feature = "listen")]
pub mod listen;
pub mod lookup;
pub mod m4a;
pub mod measure;
pub(crate) mod names;
pub(crate) mod pcm;
pub(crate) mod player;
pub mod ps3;
pub mod space;
pub mod tags;
pub mod upsample;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum EngineError {
    Cancelled,
    Failed(String),
}

impl EngineError {
    pub fn failed(s: impl std::fmt::Display) -> Self {
        EngineError::Failed(s.to_string())
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EngineError::Cancelled => write!(f, "cancelled"),
            EngineError::Failed(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// What a finished engine produced.
#[derive(Debug, Default, Clone)]
pub struct EngineOutput {
    pub outputs: Vec<PathBuf>,
    pub detail: String,
    /// Structured result for the shell, if the engine has one.
    pub data: Option<serde_json::Value>,
}

/// What one job will write, read from the input's header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    pub audio_secs: f64,
    /// The finished file, at most.
    pub out_bytes: u64,
    /// Temporary files beside it, gone when the job ends.
    pub temp_bytes: u64,
}

// DEDUP: progress and cancel exist three more times: audioproof::control::Control (fraction, cancelled),
// dsdbox_sacd::CancelToken + Event, and the closures of dsd2pcm / dsd-upsample. `Ctx` adapts each one
// (see analyse.rs Bridge, disc.rs with_token); a shared progress/cancel crate would remove the adapters.
type Sink = Box<dyn Fn(f64, &str) + Send + Sync>;

/// The handle an engine gets: a progress sink and the cancel flag.
pub struct Ctx {
    cancel: Arc<AtomicBool>,
    sink: Sink,
    last: Mutex<(Instant, f64)>,
    /// The output file `names::Names` gave the job; without it the engine takes its own `output_path`.
    pub(crate) output: Option<PathBuf>,
}

impl Ctx {
    pub fn new(cancel: Arc<AtomicBool>, sink: impl Fn(f64, &str) + Send + Sync + 'static) -> Ctx {
        Ctx {
            cancel,
            sink: Box::new(sink),
            last: Mutex::new((Instant::now() - Duration::from_secs(1), -1.0)),
            output: None,
        }
    }
    /// A context with no listener and a flag of its own, for tests and one-shot use.
    pub fn detached() -> (Ctx, Arc<AtomicBool>) {
        let flag = Arc::new(AtomicBool::new(false));
        (Ctx::new(flag.clone(), |_, _| {}), flag)
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// Reports progress (0 to 100) and a status line; rate-limited to about 10 per second
    /// (the last value of a job is always sent). Returns `false` when the job was cancelled.
    pub fn progress(&self, pct: f64, msg: &str) -> bool {
        let pct = pct.clamp(0.0, 100.0);
        let send = {
            let mut l = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if pct >= 100.0 || l.0.elapsed() >= Duration::from_millis(100) && (pct - l.1).abs() >= 0.1 {
                *l = (Instant::now(), pct);
                true
            } else {
                false
            }
        };
        if send {
            (self.sink)(pct, msg);
        }
        !self.is_cancelled()
    }
    /// Always sends a status line, keeping the percentage the job has.
    pub fn message(&self, pct: f64, msg: &str) {
        (self.sink)(pct, msg);
    }
}

pub(crate) fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".into())
}

/// A file name that is safe on Linux, macOS and Windows.
pub fn sanitize(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let t = t.trim().trim_matches('.').trim();
    if t.is_empty() {
        "untitled".into()
    } else {
        t.chars().take(120).collect()
    }
}

/// Where a file goes, given what the user chose for files that are already there.
pub(crate) enum Target {
    /// Write here; the flag says a file is replaced.
    Write(PathBuf, bool),
    Skip,
}

pub(crate) fn resolve(path: PathBuf, policy: crate::model::Existing) -> Target {
    use crate::model::Existing;
    if !path.exists() {
        return Target::Write(path, false);
    }
    match policy {
        Existing::Skip => Target::Skip,
        Existing::Replace => Target::Write(path, true),
        Existing::KeepBoth => Target::Write(keep_both_name(&path), false),
    }
}

/// Refuses a job whose output is its own input, also through a symbolic link: replacing it would destroy the source.
pub(crate) fn refuse_own_input(input: &Path, out: &Path) -> Result<(), EngineError> {
    match (input.canonicalize(), out.canonicalize()) {
        (Ok(a), Ok(b)) if a == b => Err(EngineError::failed(format!("output {} is the input file", out.display()))),
        _ => Ok(()),
    }
}

/// Gives the finished file `tmp` its name. Unless `replace` is set, a file that took the name meanwhile stays and this
/// fails; `tmp` is then left for the caller to remove, as it is after a hard link.
pub(crate) fn place(tmp: &Path, out: &Path, replace: bool) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind::AlreadyExists};
    let taken = |e: Error| match e.kind() {
        AlreadyExists => Error::new(AlreadyExists, format!("{} exists", out.display())),
        _ => e,
    };
    if replace {
        return std::fs::rename(tmp, out);
    }
    match std::fs::hard_link(tmp, out) {
        Err(e) if e.kind() != AlreadyExists => {
            // no hard links here (FAT, some network shares): claim the name with an empty file, then rename over it
            std::fs::File::create_new(out).map_err(taken)?;
            std::fs::rename(tmp, out).inspect_err(|_| {
                if out.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == 0) {
                    let _ = std::fs::remove_file(out);
                }
            })
        }
        r => r.map_err(taken),
    }
}

/// The first of `name (2).ext`, `name (3).ext`, ... that does not exist.
pub fn keep_both_name(path: &Path) -> PathBuf {
    numbered(path, |p| !p.exists())
}

/// The first of `name (2).ext`, `name (3).ext`, ... that is free.
fn numbered(path: &Path, free: impl Fn(&Path) -> bool) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| free(p))
        .expect("a free name")
}

/// The result of a job that wrote (or skipped) one file.
pub(crate) fn one_file_output(out: Option<PathBuf>, replaced: bool, dir: &Path, detail: String) -> EngineOutput {
    let summary = crate::model::Summary {
        written: usize::from(out.is_some() && !replaced),
        skipped: usize::from(out.is_none()),
        replaced: usize::from(out.is_some() && replaced),
        failed: 0,
        folder: dir.display().to_string(),
    };
    let detail = if detail.is_empty() {
        summary.text()
    } else {
        format!("{detail}; {}", summary.text())
    };
    EngineOutput {
        outputs: out.into_iter().collect(),
        detail,
        data: serde_json::to_value(&summary).ok(),
    }
}

/// Adds an engine's own figures to the summary a shell gets.
pub(crate) fn add_data(o: &mut EngineOutput, more: Option<serde_json::Value>) {
    if let (Some(serde_json::Value::Object(d)), Some(serde_json::Value::Object(m))) = (o.data.as_mut(), more) {
        d.extend(m);
    }
}

pub(crate) fn ensure_dir(p: &Path) -> Result<(), EngineError> {
    std::fs::create_dir_all(p).map_err(|e| EngineError::Failed(format!("cannot create {}: {e}", p.display())))
}
