//! Finds the DSD converters the user has installed (FFmpeg, SoX, SoX_ng, dsd2pcm), asks each for its version and
//! checks that it can read a DSF file.
//!
//! An app started from the macOS Dock does not get the shell's `PATH`, and Windows tools are rarely on it, so the
//! usual install folders of each system are searched first. Only absolute paths are run, never through a shell.

use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

// ---- what the shells show

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadsDsf {
    Yes,
    No,
    /// Not installed, or the check gave no answer (see `problem`).
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Converter {
    pub name: String,
    pub installed: bool,
    /// The program that was found; empty when there is none.
    pub path: String,
    /// Empty when the program did not tell.
    pub version: String,
    pub reads_dsf: ReadsDsf,
    /// Why it is not usable, in words for the UI (empty: nothing is wrong).
    pub problem: String,
}

/// One way to install a converter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallStep {
    pub text: String,
    /// A command for the terminal, or a web address.
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConverterSearch {
    pub converters: Vec<Converter>,
    /// How to install a converter on this system.
    pub help: Vec<InstallStep>,
    /// What limits the search itself (empty: nothing).
    pub note: String,
}

// ---- where to look

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// What the search asks of the computer; the tests use a made-up one.
pub trait Machine: Sync {
    fn os(&self) -> Os;
    /// A folder named by an environment variable, if it is set to an absolute path.
    fn env_dir(&self, name: &str) -> Option<PathBuf>;
    /// The absolute folders of `PATH`, in order.
    fn path_dirs(&self) -> Vec<PathBuf>;
    fn is_program(&self, path: &Path) -> bool;
    fn subfolders(&self, dir: &Path) -> Vec<PathBuf>;
    /// True inside a Flatpak, which does not see the programs of the system.
    fn sandboxed(&self) -> bool {
        false
    }
}

/// The computer the app runs on.
pub struct ThisMachine;

impl Machine for ThisMachine {
    fn os(&self) -> Os {
        Os::current()
    }
    fn env_dir(&self, name: &str) -> Option<PathBuf> {
        std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
    }
    fn path_dirs(&self) -> Vec<PathBuf> {
        // A relative entry would run a program from whatever folder the app was started in.
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).filter(|p| p.is_absolute()).collect()
    }
    fn is_program(&self, path: &Path) -> bool {
        let Ok(m) = std::fs::metadata(path) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            m.is_file() && m.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            m.is_file()
        }
    }
    fn subfolders(&self, dir: &Path) -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    }
    fn sandboxed(&self) -> bool {
        cfg!(target_os = "linux") && Path::new("/.flatpak-info").exists()
    }
}

/// The folders package managers put programs in, which `PATH` may lack.
pub(crate) fn usual_dirs(m: &dyn Machine) -> Vec<PathBuf> {
    match m.os() {
        Os::Linux => Vec::new(),
        Os::MacOs => {
            // Homebrew on Apple silicon, Homebrew on Intel, MacPorts, `cargo install`
            let mut v: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from).into();
            v.extend(m.env_dir("HOME").map(|h| h.join(".cargo").join("bin")));
            v
        }
        Os::Windows => {
            let mut v = Vec::new();
            let mut add = |var: &str, below: &[&str]| {
                v.extend(m.env_dir(var).map(|d| below.iter().fold(d, |d, b| d.join(b))));
            };
            // winget, for this user and for all users
            add("LOCALAPPDATA", &["Microsoft", "WinGet", "Links"]);
            add("ProgramFiles", &["WinGet", "Links"]);
            // Scoop. Its folder for all users and Chocolatey's are taken only from the variable their installers set:
            // any user may create a missing folder in C:\ProgramData, so a guessed one could hold anything.
            add("SCOOP", &["shims"]);
            add("USERPROFILE", &["scoop", "shims"]);
            add("SCOOP_GLOBAL", &["shims"]);
            add("ChocolateyInstall", &["bin"]);
            v
        }
    }
}

/// `C:\Program Files\<folder that starts with the program's name>`, with or without `bin`; the last name first,
/// which is usually the newest version.
pub(crate) fn program_files_dirs(m: &dyn Machine, program: &str) -> Vec<PathBuf> {
    if m.os() != Os::Windows {
        return Vec::new();
    }
    let mut v = Vec::new();
    for root in ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| m.env_dir(n)) {
        let mut dirs = m.subfolders(&root);
        dirs.retain(|d| {
            let name = d.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            name.starts_with(program)
        });
        dirs.sort();
        for d in dirs.into_iter().rev() {
            v.push(d.join("bin"));
            v.push(d);
        }
    }
    v
}

/// The full path of a program: the usual places first, then `PATH`.
pub fn find_program(m: &dyn Machine, program: &str) -> Option<PathBuf> {
    // On Windows only .exe: a .cmd or .bat file would run in a shell.
    let file = if m.os() == Os::Windows {
        format!("{program}.exe")
    } else {
        program.to_string()
    };
    usual_dirs(m)
        .into_iter()
        .chain(program_files_dirs(m, program))
        .chain(m.path_dirs())
        .map(|d| d.join(&file))
        .find(|p| m.is_program(p))
}

// ---- the converters

struct Known {
    name: &'static str,
    program: &'static str,
    version_arg: &'static str,
    /// The arguments that make it read a DSF file and leave nothing outside the given folder.
    read: fn(dsf: &Path, dir: &Path) -> Vec<OsString>,
}

pub(crate) fn args(list: &[&dyn AsRef<OsStr>]) -> Vec<OsString> {
    list.iter().map(|a| OsStr::to_os_string((*a).as_ref())).collect()
}

const KNOWN: [Known; 4] = [
    Known {
        name: "FFmpeg",
        program: "ffmpeg",
        version_arg: "-version",
        read: |dsf, _| args(&[&"-nostdin", &"-v", &"error", &"-i", &dsf, &"-f", &"null", &"-"]),
    },
    Known {
        name: "SoX",
        program: "sox",
        version_arg: "--version",
        read: |dsf, _| args(&[&dsf, &"-n"]),
    },
    Known {
        name: "SoX_ng",
        program: "sox_ng",
        version_arg: "--version",
        read: |dsf, _| args(&[&dsf, &"-n"]),
    },
    Known {
        name: "dsd2pcm",
        program: "dsd2pcm",
        version_arg: "--version",
        read: |dsf, dir| args(&[&dsf, &dir.join("probe.wav")]),
    },
];

/// How long a program may take to answer.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub version: Duration,
    pub probe: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            version: Duration::from_secs(3),
            probe: Duration::from_secs(1),
        }
    }
}

/// Looks for every known converter. It starts programs and waits for them: call it off the UI thread.
pub fn search(m: &dyn Machine, limits: Limits) -> ConverterSearch {
    let converters = std::thread::scope(|s| {
        let running: Vec<_> = KNOWN.iter().map(|k| (k, s.spawn(move || check(m, k, limits)))).collect();
        running
            .into_iter()
            .map(|(k, h)| h.join().unwrap_or_else(|_| missing(k, "The check failed")))
            .collect()
    });
    let note = if m.sandboxed() {
        "The Flatpak runs in a sandbox and does not see the programs installed on the system. Use one of the other packages to find them."
    } else {
        ""
    };
    ConverterSearch {
        converters,
        help: install_help(m.os()),
        note: note.into(),
    }
}

fn missing(k: &Known, problem: &str) -> Converter {
    Converter {
        name: k.name.into(),
        installed: false,
        path: String::new(),
        version: String::new(),
        reads_dsf: ReadsDsf::Unknown,
        problem: problem.into(),
    }
}

fn check(m: &dyn Machine, k: &Known, limits: Limits) -> Converter {
    let Some(path) = find_program(m, k.program) else {
        return missing(k, "Not found");
    };
    let mut c = Converter {
        installed: true,
        path: path.display().to_string(),
        ..missing(k, "")
    };
    let probe = match ProbeDir::new() {
        Ok(p) => p,
        Err(e) => {
            c.problem = format!("Not checked: no temporary file could be written ({e})");
            return c;
        }
    };
    match run(&path, &[k.version_arg.into()], &probe.dir, limits.version) {
        // A program that is only slow to start still gets its DSF check.
        Ran::Ended { out, .. } => c.version = version_in(&out),
        Ran::TimedOut => {}
        Ran::NotStarted(e) => {
            c.problem = format!("It could not be started: {e}");
            return c;
        }
    }
    match run(&path, &(k.read)(&probe.dsf, &probe.dir), &probe.dir, limits.probe) {
        Ran::Ended { ok: true, .. } => c.reads_dsf = ReadsDsf::Yes,
        Ran::Ended { ok: false, .. } => {
            c.reads_dsf = ReadsDsf::No;
            c.problem = "This build cannot read DSF files".into();
        }
        Ran::TimedOut => c.problem = "It did not finish the DSF check in time".into(),
        Ran::NotStarted(e) => c.problem = format!("It could not be started: {e}"),
    }
    c
}

/// Lets a program convert the test file to a WAV file in a folder of our own, with the arguments `args(input, output)`.
/// Returns whether it did, and what went wrong in words.
pub(crate) fn try_convert(program: &Path, args: impl Fn(&Path, &Path) -> Vec<OsString>, limit: Duration) -> (ReadsDsf, String) {
    let probe = match ProbeDir::new() {
        Ok(p) => p,
        Err(e) => return (ReadsDsf::Unknown, format!("Not checked: no temporary file could be written ({e})")),
    };
    let wav = probe.dir.join("probe.wav");
    match run(program, &args(&probe.dsf, &wav), &probe.dir, limit) {
        Ran::Ended { ok: true, .. } if std::fs::read(&wav).is_ok_and(|b| b.len() > 44) => (ReadsDsf::Yes, String::new()),
        Ran::Ended { ok: true, .. } => (
            ReadsDsf::No,
            "It ended without writing the converted file. Is it started another way?".into(),
        ),
        Ran::Ended { ok: false, .. } => (
            ReadsDsf::No,
            "It ended with an error: it cannot read DSF files, or it is started another way".into(),
        ),
        Ran::TimedOut => (ReadsDsf::Unknown, "It did not finish the DSF check in time".into()),
        Ran::NotStarted(e) => (ReadsDsf::Unknown, format!("It could not be started: {e}")),
    }
}

/// The version in the first line of a program's answer: the word after "version", else the first word that starts
/// like a number, else the whole line.
pub(crate) fn version_in(out: &str) -> String {
    let line: String = out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").into();
    let words: Vec<&str> = line.split_whitespace().collect();
    let numbered = |w: &&&str| w.strip_prefix('v').unwrap_or(w).starts_with(|c: char| c.is_ascii_digit());
    let after = words.iter().position(|w| *w == "version").and_then(|i| words.get(i + 1));
    let v: &str = match (after, words.iter().find(numbered)) {
        (Some(w), _) => w,
        (None, Some(w)) => w.strip_prefix('v').unwrap_or(w),
        (None, None) => &line,
    };
    v.chars().filter(|c| !c.is_control()).take(80).collect()
}

// ---- running a program

/// The most that is read of what a program prints; `sacdfs --help-json` is the longest, about 17 KiB.
const OUTPUT_LIMIT: u64 = 256 << 10;

pub(crate) enum Ran {
    Ended { ok: bool, out: String },
    TimedOut,
    NotStarted(std::io::Error),
}

pub(crate) fn run(program: &Path, args: &[OsString], dir: &Path, limit: Duration) -> Ran {
    let mut cmd = Command::new(program);
    // The working folder is our own: on Windows a program may load libraries from it.
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000; // no console window flashes up
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let t0 = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Ran::NotStarted(e),
    };
    // Read on another thread, which nobody waits for longer than the limit: a grandchild may keep the pipe open.
    let (tx, rx) = channel();
    if let Some(pipe) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.take(OUTPUT_LIMIT).read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if t0.elapsed() < limit => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ran::TimedOut;
            }
        }
    };
    let out = rx.recv_timeout(Duration::from_millis(500)).unwrap_or_default();
    Ran::Ended {
        ok: status.success(),
        out: String::from_utf8_lossy(&out).into_owned(),
    }
}

// ---- the test file

/// A folder of our own with a tiny DSF file in it, removed at the end.
pub(crate) struct ProbeDir {
    pub(crate) dir: PathBuf,
    dsf: PathBuf,
}

impl ProbeDir {
    pub(crate) fn new() -> std::io::Result<ProbeDir> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let name = format!(
            "dsdbox-probe-{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&dir)?; // fails when the name exists, so nobody else's folder is used
        let probe = ProbeDir {
            dsf: dir.join("probe.dsf"),
            dir,
        };
        std::fs::write(&probe.dsf, probe_dsf())?;
        Ok(probe)
    }
}

impl Drop for ProbeDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A stereo DSD64 DSF file with 46 ms of silence (the idle pattern 0x69), about 33 kB.
pub fn probe_dsf() -> Vec<u8> {
    const BLOCK: usize = 4096; // bytes per channel, fixed by the format
    const BLOCKS: usize = 4;
    const CHANNELS: usize = 2;
    let data = BLOCK * BLOCKS * CHANNELS;
    let mut f = Vec::with_capacity(92 + data);
    let u32s = |f: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|x| f.extend(x.to_le_bytes()));
    let u64s = |f: &mut Vec<u8>, v: &[u64]| v.iter().for_each(|x| f.extend(x.to_le_bytes()));
    f.extend(b"DSD ");
    u64s(&mut f, &[28, 92 + data as u64, 0]); // chunk size, file size, no metadata
    f.extend(b"fmt ");
    u64s(&mut f, &[52]);
    // format version, raw DSD, stereo, channels, rate, 1 bit (least significant bit first)
    u32s(&mut f, &[1, 0, 2, CHANNELS as u32, 2_822_400, 1]);
    u64s(&mut f, &[(BLOCK * BLOCKS * 8) as u64]); // samples per channel
    u32s(&mut f, &[BLOCK as u32, 0]);
    f.extend(b"data");
    u64s(&mut f, &[12 + data as u64]);
    f.resize(92 + data, 0x69);
    f
}

// ---- how to install one

/// The short install help of a system; `docs/converters.md` has the same with more words.
pub fn install_help(os: Os) -> Vec<InstallStep> {
    let steps: &[(&str, &str)] = match os {
        Os::MacOs => &[
            ("FFmpeg with Homebrew", "brew install ffmpeg"),
            ("FFmpeg with MacPorts", "sudo port install ffmpeg"),
            ("SoX_ng with Homebrew", "brew install sox_ng"),
        ],
        Os::Windows => &[
            ("FFmpeg with winget", "winget install --id Gyan.FFmpeg"),
            ("FFmpeg with Scoop", "scoop install ffmpeg"),
            ("FFmpeg with Chocolatey", "choco install ffmpeg"),
        ],
        Os::Linux => &[("FFmpeg on Debian and Ubuntu", "sudo apt install ffmpeg")],
    };
    let everywhere = [("dsd2pcm, with Rust installed", "cargo install dsd2pcm-cli")];
    steps
        .iter()
        .chain(&everywhere)
        .map(|(text, command)| InstallStep {
            text: (*text).into(),
            command: (*command).into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// A made-up computer. Paths are joined with the separator of the system the test runs on, on both sides.
    struct Fake {
        os: Os,
        env: HashMap<&'static str, PathBuf>,
        path: Vec<PathBuf>,
        programs: HashSet<PathBuf>,
        sandboxed: bool,
    }

    impl Fake {
        fn new(os: Os) -> Fake {
            Fake {
                os,
                env: HashMap::new(),
                path: Vec::new(),
                programs: HashSet::new(),
                sandboxed: false,
            }
        }
        fn env(mut self, name: &'static str, dir: &str) -> Fake {
            self.env.insert(name, dir.into());
            self
        }
        fn path(mut self, dir: &str) -> Fake {
            self.path.push(dir.into());
            self
        }
        fn program(mut self, parts: &[&str]) -> Fake {
            self.programs.insert(parts.iter().collect());
            self
        }
    }

    impl Machine for Fake {
        fn os(&self) -> Os {
            self.os
        }
        fn env_dir(&self, name: &str) -> Option<PathBuf> {
            self.env.get(name).cloned()
        }
        fn path_dirs(&self) -> Vec<PathBuf> {
            self.path.clone()
        }
        fn is_program(&self, path: &Path) -> bool {
            self.programs.contains(path)
        }
        fn subfolders(&self, dir: &Path) -> Vec<PathBuf> {
            let below = |p: &PathBuf| p.strip_prefix(dir).ok()?.components().next().map(|c| dir.join(c));
            self.programs.iter().filter_map(below).collect::<HashSet<_>>().into_iter().collect()
        }
        fn sandboxed(&self) -> bool {
            self.sandboxed
        }
    }

    fn joined(parts: &[&str]) -> Option<PathBuf> {
        Some(parts.iter().collect())
    }

    #[test]
    fn mac_finds_homebrew_and_macports_without_path() {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"] {
            let m = Fake::new(Os::MacOs).path("/usr/bin").program(&[dir, "ffmpeg"]);
            assert_eq!(find_program(&m, "ffmpeg"), joined(&[dir, "ffmpeg"]));
            assert_eq!(find_program(&m, "sox"), None);
        }
        let m = Fake::new(Os::MacOs)
            .env("HOME", "/Users/me")
            .program(&["/Users/me", ".cargo", "bin", "dsd2pcm"]);
        assert_eq!(find_program(&m, "dsd2pcm"), joined(&["/Users/me", ".cargo", "bin", "dsd2pcm"]));
    }

    #[test]
    fn usual_places_come_before_path() {
        let m = Fake::new(Os::MacOs)
            .path("/somewhere")
            .program(&["/somewhere", "sox"])
            .program(&["/opt/local/bin", "sox"]);
        assert_eq!(find_program(&m, "sox"), joined(&["/opt/local/bin", "sox"]));
    }

    #[test]
    fn linux_uses_path_in_order() {
        let m = Fake::new(Os::Linux)
            .path("/a")
            .path("/b")
            .path("/c")
            .program(&["/b", "ffmpeg"])
            .program(&["/c", "ffmpeg"])
            .program(&["/opt/homebrew/bin", "sox"]);
        assert_eq!(find_program(&m, "ffmpeg"), joined(&["/b", "ffmpeg"]));
        assert_eq!(find_program(&m, "sox"), None);
    }

    #[test]
    fn windows_finds_every_package_manager() {
        let cases: [(&'static str, &str, &[&str]); 6] = [
            ("LOCALAPPDATA", "L:", &["Microsoft", "WinGet", "Links"]),
            ("ProgramFiles", "P:", &["WinGet", "Links"]),
            ("SCOOP", "S:", &["shims"]),
            ("USERPROFILE", "U:", &["scoop", "shims"]),
            ("SCOOP_GLOBAL", "G:", &["shims"]),
            ("ChocolateyInstall", "C:", &["bin"]),
        ];
        for (var, root, below) in cases {
            let mut parts = vec![root];
            parts.extend(below);
            parts.push("ffmpeg.exe");
            let m = Fake::new(Os::Windows).env(var, root).program(&parts);
            assert_eq!(find_program(&m, "ffmpeg"), joined(&parts), "{var}");
            assert_eq!(
                find_program(&Fake::new(Os::Windows).program(&parts), "ffmpeg"),
                None,
                "{var} not set"
            );
        }
    }

    #[test]
    fn windows_lists_program_files() {
        let m = Fake::new(Os::Windows)
            .env("ProgramFiles", "P:")
            .env("ProgramFiles(x86)", "X:")
            .program(&["P:", "FFmpeg", "bin", "ffmpeg.exe"])
            .program(&["P:", "Other", "sox.exe"])
            .program(&["X:", "sox-14-4-1", "sox.exe"])
            .program(&["X:", "sox-14-4-2", "sox.exe"]);
        assert_eq!(find_program(&m, "ffmpeg"), joined(&["P:", "FFmpeg", "bin", "ffmpeg.exe"]));
        assert_eq!(find_program(&m, "sox"), joined(&["X:", "sox-14-4-2", "sox.exe"]));
    }

    #[test]
    fn windows_runs_no_batch_file() {
        let m = Fake::new(Os::Windows)
            .path("D:")
            .program(&["D:", "sox.cmd"])
            .program(&["D:", "sox.bat"])
            .program(&["D:", "sox"]);
        assert_eq!(find_program(&m, "sox"), None);
    }

    #[test]
    fn nothing_installed_says_not_found_with_help() {
        for os in [Os::Linux, Os::MacOs, Os::Windows] {
            let s = search(&Fake::new(os), Limits::default());
            assert_eq!(s.converters.len(), KNOWN.len());
            for c in &s.converters {
                assert_eq!(
                    (c.installed, c.problem.as_str(), c.reads_dsf),
                    (false, "Not found", ReadsDsf::Unknown)
                );
            }
            assert!(s.help.iter().any(|h| h.command.contains("ffmpeg")), "{os:?}");
            assert_eq!(s.note, "");
        }
    }

    #[test]
    fn a_sandbox_is_explained() {
        let mut m = Fake::new(Os::Linux);
        m.sandboxed = true;
        assert!(search(&m, Limits::default()).note.contains("Flatpak"));
    }

    #[test]
    fn the_user_guide_has_every_install_command() {
        let guide = include_str!("../../../docs/converters.md");
        for os in [Os::Linux, Os::MacOs, Os::Windows] {
            for h in install_help(os) {
                assert!(guide.contains(&h.command), "docs/converters.md lacks `{}`", h.command);
            }
        }
    }

    #[test]
    fn versions_are_read_from_the_first_line() {
        for (text, version) in [
            ("ffmpeg version 7.1.1 Copyright (c) 2000-2025\nbuilt with gcc 15", "7.1.1"),
            ("ffmpeg version N-118000-g1234567 Copyright", "N-118000-g1234567"),
            ("sox:      SoX v14.4.2", "14.4.2"),
            ("\r\ndsd2pcm 0.2.1\r\n", "0.2.1"),
            ("no number here", "no number here"),
            ("bad \u{1b}[31m", "bad [31m"),
            ("", ""),
        ] {
            assert_eq!(version_in(text), version);
        }
    }

    #[test]
    fn a_program_that_is_no_program_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
        std::fs::write(&file, b"\0not a program").unwrap();
        let mut m = Fake::new(Os::current()).path(dir.path().to_str().unwrap());
        m.programs.insert(file.clone());
        let s = search(&m, Limits::default());
        let c = &s.converters[0];
        assert!(c.installed);
        assert_eq!(c.path, file.display().to_string());
        assert!(c.problem.contains("could not be started"), "{}", c.problem);
        assert_eq!(c.reads_dsf, ReadsDsf::Unknown);
    }

    #[test]
    fn the_probe_folder_is_removed() {
        let p = ProbeDir::new().unwrap();
        let dir = p.dir.clone();
        assert_eq!(std::fs::read(&p.dsf).unwrap(), probe_dsf());
        drop(p);
        assert!(!dir.exists());
    }
}
