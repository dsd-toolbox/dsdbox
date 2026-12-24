//! Converters the user adds, with a made-up file window. The stand-in programs are shell scripts, so this is for Unix.
#![cfg(unix)]

use dsdbox_core::added_converters::{AddedConverter, AddedConverters, AddedState, ToolKind};
use dsdbox_core::converters::{Machine, Os, ThisMachine};
use dsdbox_core::ReadsDsf;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

/// This computer, called another system or a sandbox.
struct Pretend(Os, bool);

impl Machine for Pretend {
    fn os(&self) -> Os {
        self.0
    }
    fn env_dir(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn path_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn is_program(&self, path: &Path) -> bool {
        ThisMachine.is_program(path)
    }
    fn subfolders(&self, _: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
    fn sandboxed(&self) -> bool {
        self.1
    }
}

fn on(dir: &Path, os: Os, sandboxed: bool) -> AddedConverters {
    AddedConverters::on(dir.join("conf/dsdbox/added.json"), Box::new(Pretend(os, sandboxed)))
}

fn linux(dir: &Path) -> AddedConverters {
    on(dir, Os::Linux, false)
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn only(a: &AddedConverters) -> AddedConverter {
    let l = a.list().unwrap();
    assert_eq!(l.converters.len(), 1);
    l.converters[0].clone()
}

/// The one test that starts programs, not several: a script that is still open for writing in a process another test
/// just forked cannot be started ("text file busy").
#[test]
fn a_program_runs_only_as_the_user_allowed_it() {
    let t = tempfile::tempdir().unwrap();
    let (tool, ran) = (t.path().join("tool"), t.path().join("ran"));
    let good = format!("echo x >> '{}'\ncat \"$1\" > \"$3\"; [ \"$2\" = -o ]", ran.display());
    script(&tool, &good);
    let runs = || std::fs::read_to_string(&ran).map_or(0, |s| s.lines().count());

    let a = linux(t.path());
    let id = a.add(ToolKind::InDashOOut, || Some(tool.clone())).unwrap().unwrap();
    let c = only(&a);
    assert_eq!((c.id, c.name.as_str(), c.state), (id, "tool", AddedState::New));
    assert!(a.check(id, LIMIT).unwrap_err().contains("not allowed"));
    assert_eq!(runs(), 0, "adding, listing and a check without permission start nothing");

    a.allow(id, &c.sha256).unwrap();
    assert_eq!(only(&a).state, AddedState::Ready);
    let r = a.check(id, LIMIT).unwrap();
    assert_eq!((r.reads_dsf, r.problem.as_str()), (ReadsDsf::Yes, ""));
    assert_eq!(runs(), 1);

    // Another program of the same size in its place.
    script(&tool, &good.replace("echo x", "echo y"));
    let changed = only(&a);
    assert_eq!((changed.state, changed.size), (AddedState::Changed, c.size));
    assert!(a.check(id, LIMIT).unwrap_err().contains("has changed"));
    assert!(
        a.allow(id, &c.sha256).unwrap_err().contains("changed again"),
        "the old hash allows nothing"
    );
    assert_eq!(runs(), 1, "a changed program is not started");

    a.allow(id, &changed.sha256).unwrap();
    // The permission is in the file, not in the object.
    assert_eq!(linux(t.path()).check(id, LIMIT).unwrap().reads_dsf, ReadsDsf::Yes);
    assert_eq!(runs(), 2);

    for (body, reads, word) in [
        ("exit 3", ReadsDsf::No, "with an error"),
        ("exit 0", ReadsDsf::No, "without writing"),
        ("exec sleep 20", ReadsDsf::Unknown, "in time"),
    ] {
        script(&tool, body);
        a.allow(id, &only(&a).sha256).unwrap();
        let r = a.check(id, Duration::from_secs(1)).unwrap();
        assert_eq!(r.reads_dsf, reads, "{body}");
        assert!(r.problem.contains(word), "{body}: {}", r.problem);
    }

    std::fs::remove_file(&tool).unwrap();
    assert_eq!(only(&a).state, AddedState::Missing);
    assert!(a.check(id, LIMIT).unwrap_err().contains("not there"));
    a.remove(id).unwrap();
    assert!(a.list().unwrap().converters.is_empty());
    assert!(a.check(id, LIMIT).is_err() && a.allow(id, &c.sha256).is_err());
}

#[test]
fn the_page_gets_no_path_and_ids_are_not_used_again() {
    let t = tempfile::tempdir().unwrap();
    let tool = t.path().join("to\u{202e}ol");
    script(&tool, "exit 0");
    let a = linux(t.path());
    let first = a.add(ToolKind::InOut, || Some(tool.clone())).unwrap().unwrap();
    assert_eq!(only(&a).name, "tool", "no invisible characters");
    let json = serde_json::to_string(&a.list().unwrap()).unwrap();
    assert!(!json.contains(t.path().to_str().unwrap()), "{json}");
    assert!(a.add(ToolKind::InOut, || Some(tool.clone())).unwrap_err().contains("already"));
    a.remove(first).unwrap();
    assert_ne!(a.add(ToolKind::InOut, || Some(tool.clone())).unwrap(), Some(first));
}

#[test]
fn a_wrong_choice_adds_nothing() {
    let t = tempfile::tempdir().unwrap();
    let text = t.path().join("notes.txt");
    std::fs::write(&text, "text").unwrap();
    let a = linux(t.path());
    assert_eq!(a.add(ToolKind::Sox, || None), Ok(None));
    for p in [text, t.path().into(), t.path().join("gone"), "../bin/sh".into(), "sh".into()] {
        assert!(a.add(ToolKind::Sox, || Some(p.clone())).is_err(), "{p:?}");
    }
    let bat = t.path().join("tool.bat");
    script(&bat, "exit 0");
    let w = on(t.path(), Os::Windows, false);
    assert!(w.add(ToolKind::Sox, || Some(bat)).unwrap_err().contains(".exe"));
    let f = on(t.path(), Os::Linux, true);
    assert!(f.add(ToolKind::Sox, || panic!("no file window in the sandbox")).is_err());
    assert!(f.list().unwrap().note.contains("Flatpak"));
    assert!(a.list().unwrap().converters.is_empty());
}

#[test]
fn only_one_file_window_at_a_time() {
    let t = tempfile::tempdir().unwrap();
    let a = linux(t.path());
    let second = a.add(ToolKind::Sox, || {
        assert!(a.add(ToolKind::Sox, || None).unwrap_err().contains("already open"));
        None
    });
    assert_eq!(second, Ok(None));
}

#[test]
fn the_list_is_the_users_own_and_a_bad_one_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let tool = t.path().join("tool");
    script(&tool, "exit 0");
    let a = linux(t.path());
    let id = a.add(ToolKind::InOut, || Some(tool)).unwrap().unwrap();
    let file = t.path().join("conf/dsdbox/added.json");
    let mode = |m: u32| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
        1,
        "no temporary file is left"
    );

    mode(0o622);
    assert!(a.list().unwrap_err().contains("other users"));
    assert!(a.check(id, LIMIT).is_err());
    mode(0o600);
    std::fs::write(&file, "{").unwrap();
    assert!(a.list().unwrap_err().contains("damaged"));
    assert!(a.remove(id).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{", "a damaged list is not overwritten");
}
