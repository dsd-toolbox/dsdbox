//! Converters the user adds by hand: programs dsdbox does not know, or that are in an unusual folder.
//!
//! The user picks the program in the system's file window and says how it is started, from a short fixed list. The
//! page only ever sees a number and a name: never a path, and it cannot send one. Before every run the program is
//! compared with the size and SHA-256 the user allowed; a new or changed program is not started until the user
//! allows it. The check covers the program file itself, not the libraries it loads.

use crate::converters::{self, args, Machine, Os, ReadsDsf};
use dsdbox_sacd::text::clean_text;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long the check of an added program may take. Longer than the search allows: the first start of a new program
/// can be slow (macOS and Windows scan it), and the user has just asked for it.
pub const CHECK_LIMIT: Duration = Duration::from_secs(15);

/// How a program is started. There is no free text: a kind is the only thing the page can choose.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Ffmpeg,
    Sox,
    InOut,
    InDashOOut,
    DashIInDashOOut,
}

impl ToolKind {
    pub const ALL: [ToolKind; 5] = [
        ToolKind::Ffmpeg,
        ToolKind::Sox,
        ToolKind::InOut,
        ToolKind::InDashOOut,
        ToolKind::DashIInDashOOut,
    ];

    pub fn text(self) -> &'static str {
        match self {
            ToolKind::Ffmpeg => "FFmpeg",
            ToolKind::Sox => "SoX or SoX_ng",
            ToolKind::InOut => "dsd2pcm, or: program INPUT OUTPUT",
            ToolKind::InDashOOut => "program INPUT -o OUTPUT",
            ToolKind::DashIInDashOOut => "program -i INPUT -o OUTPUT",
        }
    }

    /// The arguments that convert a DSD file to a WAV file, one list entry per argument. No shell reads them.
    /// Both paths must be absolute, so that none can be taken for an option.
    pub fn args(self, input: &Path, output: &Path) -> Vec<OsString> {
        match self {
            ToolKind::Ffmpeg => args(&[&"-nostdin", &"-v", &"error", &"-i", &input, &"-c:a", &"pcm_s24le", &output]),
            ToolKind::Sox => args(&[&input, &"-b", &"24", &output]),
            ToolKind::InOut => args(&[&input, &output]),
            ToolKind::InDashOOut => args(&[&input, &"-o", &output]),
            ToolKind::DashIInDashOOut => args(&[&"-i", &input, &"-o", &output]),
        }
    }
}

// ---- what the page sees

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddedState {
    /// The user has not allowed it to run yet.
    New,
    Ready,
    /// Not the program the user allowed.
    Changed,
    /// Gone, or no longer a program that can be read.
    Missing,
}

/// An added converter without its path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedConverter {
    pub id: u32,
    pub name: String,
    pub kind: ToolKind,
    pub state: AddedState,
    /// Of the file as it is now; [`AddedConverters::allow`] takes the hash back. Empty when it is missing.
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindText {
    pub kind: ToolKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedList {
    pub converters: Vec<AddedConverter>,
    pub kinds: Vec<KindText>,
    /// Why none can be added (empty: they can).
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedCheck {
    pub reads_dsf: ReadsDsf,
    /// Empty: nothing is wrong.
    pub problem: String,
}

// ---- the file

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// Numbers are not used twice, so an old page cannot mean another program.
    last_id: u32,
    converters: Vec<Entry>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: u32,
    name: String,
    kind: ToolKind,
    path: PathBuf,
    size: u64,
    sha256: String,
    /// The user has allowed exactly this size and hash.
    allowed: bool,
}

struct Seen {
    size: u64,
    sha256: String,
}

fn look(m: &dyn Machine, path: &Path) -> Option<Seen> {
    if !m.is_program(path) {
        return None;
    }
    let size = std::fs::metadata(path).ok()?.len();
    let sha256 = dsd_measure::dsd::sha256_path(path).ok()?;
    Some(Seen { size, sha256 })
}

fn state_of(e: &Entry, seen: Option<&Seen>) -> AddedState {
    match seen {
        None => AddedState::Missing,
        Some(s) if s.size != e.size || s.sha256 != e.sha256 => AddedState::Changed,
        Some(_) if !e.allowed => AddedState::New,
        Some(_) => AddedState::Ready,
    }
}

const SANDBOX: &str = "The Flatpak runs in a sandbox and cannot start other programs. Use one of the other packages to add a converter.";
const UNKNOWN: &str = "This converter is not in the list any more.";

/// The list of added converters, kept in one file. It reads whole programs to compare them: call it off the UI thread.
pub struct AddedConverters {
    file: PathBuf,
    machine: Box<dyn Machine + Send>,
    lock: Mutex<()>,
    choosing: Mutex<()>,
}

impl AddedConverters {
    /// `file`: usually [`crate::settings::added_converters_path`].
    pub fn new(file: PathBuf) -> AddedConverters {
        AddedConverters::on(file, Box::new(converters::ThisMachine))
    }

    /// With another [`Machine`], for tests.
    pub fn on(file: PathBuf, machine: Box<dyn Machine + Send>) -> AddedConverters {
        AddedConverters {
            file,
            machine,
            lock: Mutex::new(()),
            choosing: Mutex::new(()),
        }
    }

    fn locked(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn list(&self) -> Result<AddedList, String> {
        let stored = {
            let _l = self.locked();
            load(&self.file)?
        };
        let converters = stored.converters.iter().map(|e| {
            let seen = look(&*self.machine, &e.path);
            let state = state_of(e, seen.as_ref());
            let (size, sha256) = seen.map_or((0, String::new()), |s| (s.size, s.sha256));
            AddedConverter {
                id: e.id,
                name: e.name.clone(),
                kind: e.kind,
                state,
                size,
                sha256,
            }
        });
        Ok(AddedList {
            converters: converters.collect(),
            kinds: ToolKind::ALL
                .iter()
                .map(|k| KindText {
                    kind: *k,
                    text: k.text().into(),
                })
                .collect(),
            note: if self.machine.sandboxed() { SANDBOX.into() } else { String::new() },
        })
    }

    /// Asks for a program with `choose` (the system's file window) and adds it. Nothing is started. Returns its id, or
    /// `None` when the user closed the window.
    pub fn add(&self, kind: ToolKind, choose: impl FnOnce() -> Option<PathBuf>) -> Result<Option<u32>, String> {
        if self.machine.sandboxed() {
            return Err(SANDBOX.into());
        }
        let path = {
            let Ok(_one) = self.choosing.try_lock() else {
                return Err("The file window is already open.".into());
            };
            match choose() {
                Some(p) => p,
                None => return Ok(None),
            }
        };
        if !path.is_absolute() || path.to_str().is_none() {
            return Err("The name of this file or of its folder cannot be stored.".into());
        }
        let exe = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        if self.machine.os() == Os::Windows && !exe {
            // A .cmd or .bat file would run in a shell.
            return Err("Choose a program (.exe).".into());
        }
        if !self.machine.is_program(&path) {
            return Err("This file is not a program that can be started.".into());
        }
        let seen = look(&*self.machine, &path).ok_or("This program cannot be read.")?;
        let name = clean_text(&path.file_name().unwrap_or_default().to_string_lossy());

        let _l = self.locked();
        let mut stored = load(&self.file)?;
        if stored.converters.iter().any(|e| e.path == path && e.kind == kind) {
            return Err("This program is already in the list.".into());
        }
        let id = stored.last_id.checked_add(1).ok_or("The list is full.")?;
        stored.last_id = id;
        stored.converters.push(Entry {
            id,
            name: if name.is_empty() { "program".into() } else { name },
            kind,
            path,
            size: seen.size,
            sha256: seen.sha256,
            allowed: false,
        });
        save(&self.file, &stored)?;
        Ok(Some(id))
    }

    /// The user allows the program whose hash the page showed. Refused when the file has changed again since.
    pub fn allow(&self, id: u32, sha256: &str) -> Result<(), String> {
        let _l = self.locked();
        let mut stored = load(&self.file)?;
        let e = stored.converters.iter_mut().find(|e| e.id == id).ok_or(UNKNOWN)?;
        let seen = look(&*self.machine, &e.path).ok_or("This program is not there any more.")?;
        if seen.sha256 != sha256 {
            return Err("The program has changed again. It was not started.".into());
        }
        e.size = seen.size;
        e.sha256 = seen.sha256;
        e.allowed = true;
        save(&self.file, &stored)
    }

    pub fn remove(&self, id: u32) -> Result<(), String> {
        let _l = self.locked();
        let mut stored = load(&self.file)?;
        stored.converters.retain(|e| e.id != id);
        save(&self.file, &stored)
    }

    /// The program of an entry, if it is the one the user allowed. Every run goes through here, just before the start.
    fn verified(&self, id: u32) -> Result<Entry, String> {
        if self.machine.sandboxed() {
            return Err(SANDBOX.into());
        }
        let stored = {
            let _l = self.locked();
            load(&self.file)?
        };
        let e = stored.converters.into_iter().find(|e| e.id == id).ok_or(UNKNOWN)?;
        match state_of(&e, look(&*self.machine, &e.path).as_ref()) {
            AddedState::Ready => Ok(e),
            AddedState::New => Err("You have not allowed this program yet. It was not started.".into()),
            AddedState::Changed => Err("This program has changed since you allowed it. It was not started.".into()),
            AddedState::Missing => Err("This program is not there any more.".into()),
        }
    }

    /// Lets the program convert a tiny DSF file.
    pub fn check(&self, id: u32, limit: Duration) -> Result<AddedCheck, String> {
        let e = self.verified(id)?;
        let (reads_dsf, problem) = converters::try_convert(&e.path, |i, o| e.kind.args(i, o), limit);
        Ok(AddedCheck { reads_dsf, problem })
    }
}

fn load(file: &Path) -> Result<Stored, String> {
    let bad = |why: &str| {
        format!(
            "The list of added converters ({}) cannot be used: {why}",
            crate::settings::ADDED_CONVERTERS
        )
    };
    // The list says which programs may run, so nobody else may be able to write it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(file).is_ok_and(|m| m.permissions().mode() & 0o022 != 0) {
            return Err(bad("other users can change it"));
        }
    }
    match std::fs::read(file) {
        Ok(b) => serde_json::from_slice(&b).map_err(|_| bad("it is damaged")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(bad(&e.to_string())),
    }
}

/// Writes a new file that only the user can read, then puts it in place of the old one. On Windows the user's
/// configuration folder already keeps other users out.
fn save(file: &Path, stored: &Stored) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        let dir = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let new = file.with_extension(format!("{}.new", std::process::id()));
        let _ = std::fs::remove_file(&new); // left by a crash
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&new)?;
        let done = f
            .write_all(&serde_json::to_vec_pretty(stored)?)
            .and_then(|()| f.sync_all())
            .and_then(|()| {
                drop(f);
                std::fs::rename(&new, file)
            });
        if done.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        done
    };
    write().map_err(|e| format!("The list of added converters could not be saved: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_argument_is_fixed_or_one_whole_path() {
        let (i, o) = (Path::new("/a b/$(x);'\".dsf"), Path::new("/c d/o.wav"));
        for k in ToolKind::ALL {
            let a = k.args(i, o);
            assert_eq!(a.iter().filter(|a| *a == i.as_os_str()).count(), 1, "{k:?}");
            assert_eq!(a.last().unwrap(), o.as_os_str(), "{k:?}");
            for x in a.iter().filter(|a| *a != i.as_os_str() && *a != o.as_os_str()) {
                assert!(!x.to_string_lossy().contains([' ', '/']), "{k:?}: {x:?}");
            }
        }
    }

    #[test]
    fn a_command_is_not_a_kind() {
        for s in ["\"sh -c id\"", "\"../ffmpeg\"", "\"\"", "{\"args\":[\"-c\"]}"] {
            assert!(serde_json::from_str::<ToolKind>(s).is_err(), "{s}");
        }
        assert_eq!(serde_json::from_str::<ToolKind>("\"in_out\"").unwrap(), ToolKind::InOut);
    }
}
