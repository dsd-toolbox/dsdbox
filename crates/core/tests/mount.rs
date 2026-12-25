//! sacdfs as a child process: with a made-up one, and with the real one where it can mount.

use dsdbox_core::{Mount, MountPhase, MountSpec, MountStatus};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(30);

fn start_with(mount: &Mount, program: &Path, arguments: &[&str]) -> Receiver<MountStatus> {
    let (tx, rx) = channel();
    let spec = MountSpec {
        program: program.display().to_string(),
        arguments: arguments.iter().map(|a| a.to_string()).collect(),
    };
    mount.start(spec, move |s| drop(tx.send(s)));
    rx
}

fn until(rx: &Receiver<MountStatus>, what: impl Fn(&MountStatus) -> bool) -> MountStatus {
    let end = Instant::now() + LONG;
    let mut last = None;
    while let Ok(s) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if what(&s) {
            return s;
        }
        last = Some(s);
    }
    panic!("it did not come; the last was {last:?}");
}

fn ended(rx: &Receiver<MountStatus>) -> MountStatus {
    until(rx, |s| !s.is_running())
}

#[cfg(unix)]
mod with_a_script {
    use super::*;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// A script that does what its SOURCE says. Written once, before any test starts a program: a file that is still open for
    /// writing in a process another test just forked cannot be started ("text file busy").
    fn fake() -> &'static Path {
        static FAKE: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
        let script = r#"#!/bin/sh
for a; do from=$at; at=$a; done
log() { echo "[2026-12-25T10:00:00Z INFO  sacdfs] $*" >&2; }
case $from in
  /works) trap 'log "unmounted $at"; exit 0' TERM; log "mounted $from on $at"; echo "$RUST_LOG" >&2;;
  /slow) log 'reading 9000 images';;
  /hangs) trap '' TERM; log "mounted on $at";;
  /refuses) echo 'sacdfs: /refuses: No such file or directory' >&2; exit 1;;
  /silent) exit 3;;
  /unmounted-by-another) log "mounted on $at"; exit 0;;
  /breaks) log "mounted on $at"; i=0; while [ $i -lt 300 ]; do echo "line $i" >&2; i=$((i+1)); done; exit 1;;
esac
while :; do sleep 0.1; done
"#;
        let (_, path) = FAKE.get_or_init(|| {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("sacdfs");
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            (dir, path)
        });
        path
    }

    fn start(mount: &Mount, program: &Path, source: &str, at: &Path) -> Receiver<MountStatus> {
        start_with(mount, program, &["--format=dsf", source, at.to_str().unwrap()])
    }

    const NOWHERE: &str = "/nowhere/tracks";

    #[test]
    fn it_mounts_and_stops_when_asked() {
        let mount = Mount::new(LONG);
        assert!(mount.wait(Duration::ZERO), "nothing runs yet");
        std::env::set_var("RUST_LOG", "off");
        let rx = start(&mount, fake(), "/works", Path::new(NOWHERE));
        let s = until(&rx, |s| s.phase == MountPhase::Mounted);
        assert!(s.log[0].ends_with("mounted /works on /nowhere/tracks"), "{:?}", s.log);
        assert!(!mount.wait(Duration::ZERO));
        let second = start(&mount, fake(), "/silent", Path::new(NOWHERE));
        assert!(second.recv().is_err(), "one at a time");
        mount.stop();
        until(&rx, |s| s.phase == MountPhase::Stopping);
        let s = ended(&rx);
        assert_eq!((s.phase, s.forced, s.was_mounted), (MountPhase::Stopped, false, true));
        assert!(s.log.last().unwrap().ends_with("unmounted /nowhere/tracks"), "{:?}", s.log);
        assert!(!s.log.iter().any(|l| l == "off"), "RUST_LOG is not passed on");
        assert!(mount.wait(Duration::ZERO));
        let again = start(&mount, fake(), "/silent", Path::new(NOWHERE));
        assert_eq!(ended(&again).phase, MountPhase::Failed);
    }

    #[test]
    fn a_start_can_be_given_up() {
        let mount = Mount::new(LONG);
        let rx = start(&mount, fake(), "/slow", Path::new(NOWHERE));
        let s = until(&rx, |s| !s.log.is_empty());
        assert_eq!(s.phase, MountPhase::Starting);
        mount.stop();
        let s = ended(&rx);
        assert_eq!((s.phase, s.forced, s.was_mounted), (MountPhase::Stopped, false, false));
    }

    #[test]
    fn one_that_hangs_is_ended_by_force() {
        let mount = Mount::new(Duration::from_millis(300));
        let rx = start(&mount, fake(), "/hangs", Path::new(NOWHERE));
        until(&rx, |s| s.phase == MountPhase::Mounted);
        mount.stop();
        let s = ended(&rx);
        assert_eq!((s.phase, s.forced), (MountPhase::Stopped, true));
    }

    #[test]
    fn an_end_of_its_own_is_told_with_the_log() {
        let run = |program: &Path, source| ended(&start(&Mount::default(), program, source, Path::new(NOWHERE)));
        let s = run(fake(), "/refuses");
        assert_eq!((s.phase, s.was_mounted), (MountPhase::Failed, false));
        assert_eq!(s.log, ["sacdfs: /refuses: No such file or directory"]);

        let s = run(fake(), "/silent");
        assert_eq!(s.phase, MountPhase::Failed);
        assert!(s.log[0].contains("without a message") && s.log[0].contains('3'), "{:?}", s.log);

        let s = run(fake(), "/unmounted-by-another");
        assert_eq!((s.phase, s.was_mounted), (MountPhase::Stopped, true));

        let s = run(fake(), "/breaks");
        assert_eq!((s.phase, s.was_mounted, s.needs), (MountPhase::Failed, true, None));
        assert_eq!((s.log.len(), s.log.last().unwrap().as_str()), (200, "line 299"));

        let s = run(Path::new("/nowhere/sacdfs"), "/works");
        assert_eq!(s.phase, MountPhase::Failed);
        assert!(s.log[0].contains("could not be started"), "{:?}", s.log);
    }

    /// With `DSDBOX_TEST_SACDFS`, the path of a real sacdfs, on a Linux that has FUSE (.github/workflows/ui-suite.yml).
    #[cfg(target_os = "linux")]
    #[test]
    fn a_real_sacdfs_mounts_and_unmounts() {
        let Some(sacdfs) = std::env::var_os("DSDBOX_TEST_SACDFS") else {
            eprintln!("not run: DSDBOX_TEST_SACDFS is not set");
            return;
        };
        let t = tempfile::tempdir().unwrap();
        let (images, tracks) = (t.path().join("disc images"), t.path().join("my tracks"));
        std::fs::create_dir(&images).unwrap();
        std::fs::create_dir(&tracks).unwrap();
        let image = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/full-text.iso");
        std::fs::copy(image, images.join("disc.iso")).unwrap();
        let count = || std::fs::read_dir(&tracks).unwrap().count();
        for by_force in [false, true] {
            // no time to stop by itself: the mount that is left behind must go too
            let mount = Mount::new(if by_force { Duration::ZERO } else { LONG });
            let rx = start(&mount, Path::new(&sacdfs), images.to_str().unwrap(), &tracks);
            until(&rx, |s| {
                assert!(s.is_running(), "{s:?}");
                s.phase == MountPhase::Mounted
            });
            assert_eq!(count(), 1, "the folder of the disc");
            mount.stop();
            let s = ended(&rx);
            assert_eq!(s.phase, MountPhase::Stopped, "{s:?}");
            assert!(by_force || !s.forced, "{s:?}");
            assert_eq!(count(), 0, "unmounted");
        }
    }
}

/// The other end of the next test, which starts this program again: it runs until it is ended.
#[cfg(windows)]
#[test]
#[ignore = "started by ctrl_break_ends_it"]
fn runs_until_ended() {
    eprintln!("mounted on nothing");
    std::thread::sleep(2 * LONG);
}

#[cfg(windows)]
#[test]
fn ctrl_break_ends_it() {
    #[link(name = "kernel32")]
    extern "system" {
        fn FreeConsole() -> i32;
    }
    // SAFETY: takes nothing. The desktop app has no console either.
    unsafe { FreeConsole() };
    let mount = Mount::new(LONG);
    let program = std::env::current_exe().unwrap();
    let rx = start_with(&mount, &program, &["--nocapture", "--ignored", "--exact", "runs_until_ended"]);
    until(&rx, |s| s.phase == MountPhase::Mounted);
    mount.stop();
    let s = ended(&rx);
    assert_eq!((s.phase, s.forced), (MountPhase::Stopped, false), "{s:?}");
    assert!(mount.wait(Duration::ZERO));
}
