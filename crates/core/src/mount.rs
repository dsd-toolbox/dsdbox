//! Runs sacdfs as a child process: starts it, reads its log, says when it has mounted, and stops it cleanly. sacdfs mounts
//! through FUSE on Linux, WinFsp on Windows and the system's NFS client on macOS.

use crate::converters::{run, Machine, Os, Ran, ThisMachine};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long sacdfs may take to stop before it is ended by force. By itself it waits 10 seconds for files that are still open.
pub const STOP_LIMIT: Duration = Duration::from_secs(15);

/// How many of the last lines of the log are kept.
const LOG_LINES: usize = 200;
/// A longer line of the log is cut into several.
const LINE_BYTES: u64 = 4096;

/// What to start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountSpec {
    /// The sacdfs that was found.
    pub program: String,
    /// Its options, then the folder with the images, then the mount point.
    pub arguments: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountPhase {
    /// sacdfs reads the images before it mounts, which can take minutes.
    Starting,
    Mounted,
    Stopping,
    /// It ended because it was asked to, or was unmounted by another program.
    Stopped,
    /// It ended by itself; the log says why.
    Failed,
}

/// What sacdfs needs from the system and did not find.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountNeeds {
    /// `/dev/fuse` or the `fusermount3` program (Linux).
    Fuse,
    WinFsp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountStatus {
    pub phase: MountPhase,
    /// The last lines sacdfs wrote.
    pub log: Vec<String>,
    /// The folder was mounted at some time.
    pub was_mounted: bool,
    /// It did not stop in time and was ended by force.
    pub forced: bool,
    /// Set when it failed for want of this.
    pub needs: Option<MountNeeds>,
}

impl MountStatus {
    pub fn starting() -> MountStatus {
        MountStatus {
            phase: MountPhase::Starting,
            log: Vec::new(),
            was_mounted: false,
            forced: false,
            needs: None,
        }
    }

    /// sacdfs runs.
    pub fn is_running(&self) -> bool {
        matches!(self.phase, MountPhase::Starting | MountPhase::Mounted | MountPhase::Stopping)
    }
}

/// At most one sacdfs at a time.
pub struct Mount {
    run: Mutex<Option<Arc<Run>>>,
    stop_limit: Duration,
}

impl Default for Mount {
    fn default() -> Mount {
        Mount::new(STOP_LIMIT)
    }
}

/// What the threads of one sacdfs share.
#[derive(Default)]
struct Run {
    state: Mutex<RunState>,
    changed: Condvar,
}

#[derive(Default)]
struct RunState {
    log: VecDeque<String>,
    /// There are lines that `tell` has not had yet.
    fresh: bool,
    log_ended: bool,
    says_mounted: bool,
    stop: bool,
    ended: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Mount {
    pub fn new(stop_limit: Duration) -> Mount {
        Mount {
            run: Mutex::new(None),
            stop_limit,
        }
    }

    /// Starts sacdfs and returns at once. `tell` is called from another thread after each change; the last call has the
    /// phase `Stopped` or `Failed`. Does nothing while a sacdfs runs.
    pub fn start(&self, spec: MountSpec, tell: impl Fn(MountStatus) + Send + 'static) {
        let mut current = lock(&self.run);
        if current.as_ref().is_some_and(|r| !lock(&r.state).ended) {
            return;
        }
        let run = Arc::new(Run::default());
        *current = Some(run.clone());
        let limit = self.stop_limit;
        std::thread::spawn(move || {
            let last = supervise(&run, &spec, limit, &tell);
            lock(&run.state).ended = true; // before `tell`: the answer to it may be a new start
            run.changed.notify_all();
            tell(last);
        });
    }

    /// Asks sacdfs to unmount and end, and returns at once.
    pub fn stop(&self) {
        if let Some(run) = &*lock(&self.run) {
            lock(&run.state).stop = true;
            run.changed.notify_all();
        }
    }

    /// Waits until no sacdfs runs; false when one still does after `limit`.
    pub fn wait(&self, limit: Duration) -> bool {
        let Some(run) = lock(&self.run).clone() else { return true };
        let (state, _) = run
            .changed
            .wait_timeout_while(lock(&run.state), limit, |s| !s.ended)
            .unwrap_or_else(PoisonError::into_inner);
        state.ended
    }
}

/// Starts sacdfs and stays with it until it has ended; returns how that was.
fn supervise(run: &Arc<Run>, spec: &MountSpec, stop_limit: Duration, tell: &dyn Fn(MountStatus)) -> MountStatus {
    let mountpoint = Path::new(spec.arguments.last().map_or("", String::as_str));
    let place = Place::new(mountpoint);
    let mut status = MountStatus::starting();
    let mut child = match command(spec).spawn() {
        Ok(c) => c,
        Err(e) => {
            status.phase = MountPhase::Failed;
            status.log.push(format!("sacdfs could not be started: {e}"));
            return status;
        }
    };
    if let Some(pipe) = child.stderr.take() {
        let run = run.clone();
        std::thread::spawn(move || read_log(pipe, &run));
    }
    let mut force_at = None;
    let exit = loop {
        let mut s = lock(&run.state);
        if !s.fresh && (!s.stop || force_at.is_some()) {
            let tick = if status.phase == MountPhase::Starting { 100 } else { 500 };
            let waited = run.changed.wait_timeout(s, Duration::from_millis(tick));
            s = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        let (fresh, stop, says_mounted) = (std::mem::take(&mut s.fresh), s.stop, s.says_mounted);
        if fresh {
            status.log = s.log.iter().cloned().collect();
        }
        drop(s);

        let phase = status.phase;
        if !status.was_mounted && (says_mounted || place.is_mounted()) {
            status.was_mounted = true;
            if phase == MountPhase::Starting {
                status.phase = MountPhase::Mounted;
            }
        }
        if stop && force_at.is_none() {
            let asked = system::ask_to_stop(&child);
            force_at = Some(Instant::now() + if asked { stop_limit } else { Duration::ZERO });
            status.phase = MountPhase::Stopping;
        }
        if let Ok(Some(exit)) = child.try_wait() {
            break exit;
        }
        if !status.forced && force_at.is_some_and(|t| Instant::now() >= t) {
            status.forced = child.kill().is_ok();
        }
        if fresh || status.phase != phase {
            tell(status.clone());
        }
        if fresh {
            std::thread::sleep(Duration::from_millis(50)); // a flood of lines comes in few pieces
        }
    };
    // The rest of the log. Not for long: a program that sacdfs started may keep the pipe open.
    let s = run
        .changed
        .wait_timeout_while(lock(&run.state), Duration::from_millis(500), |s| !s.log_ended);
    let s = s.unwrap_or_else(PoisonError::into_inner).0;
    status.log = s.log.iter().cloned().collect();
    status.was_mounted |= s.says_mounted;
    drop(s);

    let wanted = force_at.is_some() || (exit.success() && status.was_mounted);
    status.phase = if wanted { MountPhase::Stopped } else { MountPhase::Failed };
    if status.phase == MountPhase::Failed {
        if status.log.is_empty() {
            status.log.push(format!("sacdfs ended without a message ({exit})."));
        }
        if !status.was_mounted {
            status.needs = missing(&ThisMachine, Path::new("/dev/fuse").exists(), &status.log);
        }
    }
    if status.forced && status.was_mounted {
        detach(mountpoint);
    }
    status
}

/// What dsdbox adds on Linux: without the first sacdfs would leave for the background, without the second it only logs warnings.
pub(crate) const LINUX_ARGUMENTS: [&str; 2] = ["--foreground", "--verbose"];

pub(crate) fn command(spec: &MountSpec) -> Command {
    let mut cmd = Command::new(&spec.program);
    if cfg!(target_os = "linux") {
        cmd.args(LINUX_ARGUMENTS);
    }
    cmd.args(&spec.arguments)
        .env_remove("RUST_LOG") // it could turn off the line that says it has mounted
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // On Windows a program may load libraries from its working folder.
    if let Some(dir) = Path::new(&spec.program).parent().filter(|d| d.is_absolute()) {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200; // for `ask_to_stop`
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    cmd
}

fn read_log(pipe: impl Read, run: &Run) {
    let mut pipe = BufReader::new(pipe);
    let mut bytes = Vec::new();
    while matches!((&mut pipe).take(LINE_BYTES).read_until(b'\n', &mut bytes), Ok(n) if n > 0) {
        let line: String = String::from_utf8_lossy(&bytes).chars().filter(|c| !c.is_control()).collect();
        bytes.clear();
        if line.trim().is_empty() {
            continue;
        }
        let mut s = lock(&run.state);
        s.says_mounted |= says_mounted(&line);
        if s.log.len() == LOG_LINES {
            s.log.pop_front();
        }
        s.log.push_back(line);
        s.fresh = true;
        run.changed.notify_all();
    }
    lock(&run.state).log_ended = true;
    run.changed.notify_all();
}

/// `[time INFO  sacdfs] mounted SOURCE on S:` on Windows, `mounted on FOLDER` on macOS.
fn says_mounted(line: &str) -> bool {
    let message = line.split_once("] ").map_or(line, |(_, m)| m);
    message.starts_with("mounted ")
}

/// Where sacdfs is to mount, with the mounts that were there before. Linux lists the mounts, so the log is not needed there;
/// looking into the folder itself could hang.
struct Place {
    path: PathBuf,
    before: Vec<String>,
}

impl Place {
    fn new(mountpoint: &Path) -> Place {
        // the list has the path without links; a dead mount cannot be resolved, and is written as it is
        let path = mountpoint.canonicalize().unwrap_or_else(|_| mountpoint.to_path_buf());
        let before = mounts_at(&mount_list(), &path);
        Place { path, before }
    }

    fn is_mounted(&self) -> bool {
        mounts_at(&mount_list(), &self.path).iter().any(|id| !self.before.contains(id))
    }
}

fn mount_list() -> Vec<u8> {
    if cfg!(target_os = "linux") {
        std::fs::read("/proc/self/mountinfo").unwrap_or_default()
    } else {
        Vec::new()
    }
}

/// The ids of the FUSE file systems mounted on `path`, from the text of `/proc/self/mountinfo` (see proc_pid_mountinfo(5)).
fn mounts_at(list: &[u8], path: &Path) -> Vec<String> {
    let list = String::from_utf8_lossy(list);
    let path = path.to_string_lossy();
    let at = |line: &str| {
        let (mount, filesystem) = line.split_once(" - ")?;
        let mut fields = mount.split(' ');
        let (id, on) = (fields.next()?, fields.nth(3)?);
        (filesystem.starts_with("fuse") && unescaped(on) == path).then(|| id.to_owned())
    };
    list.lines().filter_map(at).collect()
}

/// The list writes a space, tab, line feed and backslash in a path as `\040` and so on.
fn unescaped(path: &str) -> String {
    [(r"\040", " "), (r"\011", "\t"), (r"\012", "\n"), (r"\134", r"\")]
        .iter()
        .fold(path.to_owned(), |p, (code, c)| p.replace(code, c))
}

/// What the system lacks, looked up after sacdfs has failed.
fn missing(m: &dyn Machine, fuse_device: bool, log: &[String]) -> Option<MountNeeds> {
    match m.os() {
        Os::Linux => {
            let mut dirs = m.path_dirs();
            dirs.extend(["/usr/bin", "/bin"].map(PathBuf::from));
            let helper = dirs
                .iter()
                .any(|d| ["fusermount3", "fusermount"].iter().any(|p| m.is_program(&d.join(p))));
            (!fuse_device || !helper).then_some(MountNeeds::Fuse)
        }
        Os::Windows => log
            .iter()
            .any(|l| l.contains("WinFsp is not installed"))
            .then_some(MountNeeds::WinFsp),
        Os::MacOs => None,
    }
}

/// Removes the mount that a sacdfs ended by force leaves behind: programs that look into it would get errors, or wait.
/// On Windows the drive goes away with the process.
fn detach(mountpoint: &Path) {
    let tools: &[(&str, &str)] = match Os::current() {
        Os::Linux => &[("fusermount3", "-uz"), ("fusermount", "-uz")],
        Os::MacOs => &[("/sbin/umount", "-f")],
        Os::Windows => &[],
    };
    for (tool, how) in tools {
        let args = [how.into(), mountpoint.into()];
        if !matches!(
            run(Path::new(tool), &args, Path::new("/"), Duration::from_secs(5)),
            Ran::NotStarted(_)
        ) {
            break;
        }
    }
}

/// std can only end a child by force.
#[allow(unsafe_code)]
mod system {
    use super::Child;

    /// Asks the program to end as a service manager does; false when it could not be asked.
    #[cfg(unix)]
    pub fn ask_to_stop(child: &Child) -> bool {
        let Ok(pid) = libc::pid_t::try_from(child.id()) else { return false };
        // SAFETY: kill(2) takes no pointers. The child was not waited for yet, so the id is still its own.
        unsafe { libc::kill(pid, libc::SIGTERM) == 0 }
    }

    /// Sends Ctrl+Break to the console of the program, which it has without a window. Only its process group gets it, so not
    /// this program. A program with a console of its own cannot join another one: false.
    #[cfg(windows)]
    pub fn ask_to_stop(child: &Child) -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn AttachConsole(process: u32) -> i32;
            fn FreeConsole() -> i32;
            fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
        }
        const CTRL_BREAK_EVENT: u32 = 1;
        // SAFETY: the signatures are those of wincon.h and none takes a pointer. The child was started as the first of a
        // process group, whose id is its own; `child` keeps the process open, so the id is not given to another.
        unsafe {
            if AttachConsole(child.id()) == 0 {
                return false;
            }
            let sent = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) != 0;
            FreeConsole();
            sent
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_says_when_it_has_mounted() {
        for (line, want) in [
            (r"[2026-12-25T10:00:00Z INFO  sacdfs_win::run] mounted D:\Music on S:", true),
            ("[2026-12-25T10:00:00Z INFO  sacdfs::nfs::serve] mounted on /Users/me/SACD", true),
            ("[2026-12-25T10:00:00Z INFO  sacdfs::nfs::serve] unmounted /Users/me/SACD", false),
            ("[2026-12-25T10:00:00Z WARN  sacdfs] /iso/mounted x.iso: cannot be read", false),
            ("sacdfs: something is mounted there", false),
        ] {
            assert_eq!(says_mounted(line), want, "{line}");
        }
    }

    #[test]
    fn a_mount_is_found_in_the_list_of_linux() {
        let list = br"24 1 0:22 / /proc rw,nosuid shared:5 - proc proc rw
90 24 0:51 / /music/my\040tracks ro,nosuid,nodev shared:9 master:1 - fuse.sacdfs sacdfs ro,user_id=1000
91 24 8:1 / /music/disk rw - ext4 /dev/sda1 rw
92 24 0:52 / /music/a\134040b ro - fuse sacdfs ro
";
        let at = |p: &str| mounts_at(list, Path::new(p));
        assert_eq!(at("/music/my tracks"), ["90"]);
        assert_eq!(at(r"/music/a\040b"), ["92"]);
        for other in ["/music", "/music/disk", "/proc", ""] {
            assert!(at(other).is_empty(), "{other}");
        }
    }

    struct Has(Os, &'static [&'static str]);
    impl Machine for Has {
        fn os(&self) -> Os {
            self.0
        }
        fn env_dir(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn path_dirs(&self) -> Vec<PathBuf> {
            vec!["/opt/bin".into()]
        }
        fn is_program(&self, path: &Path) -> bool {
            self.1.iter().any(|p| Path::new(p) == path)
        }
        fn subfolders(&self, _: &Path) -> Vec<PathBuf> {
            vec![]
        }
    }

    #[test]
    fn what_the_system_lacks_is_named() {
        let linux = |programs, device| missing(&Has(Os::Linux, programs), device, &[]);
        assert_eq!(linux(&["/usr/bin/fusermount3"], true), None);
        assert_eq!(linux(&["/opt/bin/fusermount"], true), None);
        assert_eq!(linux(&["/usr/bin/fusermount3"], false), Some(MountNeeds::Fuse));
        assert_eq!(linux(&[], true), Some(MountNeeds::Fuse));
        let log = ["sacdfs-win: WinFsp is not installed (winfsp-x64.dll not found in WinFsp's folder)".to_owned()];
        assert_eq!(missing(&Has(Os::Windows, &[]), false, &log), Some(MountNeeds::WinFsp));
        assert_eq!(missing(&Has(Os::Windows, &[]), false, &[]), None);
        assert_eq!(missing(&Has(Os::MacOs, &[]), false, &[]), None);
    }
}
