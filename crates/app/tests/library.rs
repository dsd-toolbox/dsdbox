//! Drives the Library page the way a front end does. The programs it finds are made up: shell scripts in a folder that
//! is the whole computer.

use dsdbox_app::library::{update, view, Effect, Intent, Reply, State, ViewModel};
use dsdbox_core::{SacdfsSearch, SacdfsState};

struct App(State);

impl App {
    fn send(&mut self, i: Intent) -> Vec<Effect> {
        let (state, effects) = update(self.0.clone(), i);
        self.0 = state;
        effects
    }
    fn view(&self) -> ViewModel {
        view(&self.0)
    }
}

/// The page after it was opened and this was found.
fn page(found: Result<SacdfsSearch, String>) -> ViewModel {
    let mut app = App(State::default());
    assert_eq!(app.send(Intent::Open), [Effect::FindSacdfs]);
    assert_eq!(app.send(Intent::Reply(Reply::Found(found))), []);
    app.view()
}

fn search(state: SacdfsState) -> SacdfsSearch {
    let install = vec![dsdbox_core::InstallStep {
        text: "Fedora".into(),
        command: "sudo dnf install sacdfs".into(),
    }];
    SacdfsSearch {
        state,
        path: "/usr/bin/sacdfs".into(),
        version: "0.11.1".into(),
        minimum: "0.12.0".into(),
        problem: "it did not tell its version in time".into(),
        install,
    }
}

#[test]
fn it_looks_once_by_itself_and_again_when_asked() {
    let mut app = App(State::default());
    assert_eq!(app.send(Intent::Open), [Effect::FindSacdfs]);
    let v = app.view();
    assert_eq!((v.status.as_str(), v.can_check), ("Looking for sacdfs…", false));
    assert_eq!(app.send(Intent::Open), [], "a search is under way");
    assert_eq!(app.send(Intent::CheckAgain), [], "a search is under way");
    app.send(Intent::Reply(Reply::Found(Ok(search(SacdfsState::Missing)))));
    assert!(app.view().can_check);
    assert_eq!(app.send(Intent::Open), [], "it has looked");
    assert_eq!(app.send(Intent::CheckAgain), [Effect::FindSacdfs]);
    let v = app.view();
    assert_eq!((v.check_label, v.can_check), ("Checking…", false));
    assert_eq!(
        v.status, "sacdfs is not installed.",
        "the last answer stays until the new one comes"
    );
}

#[test]
fn an_answer_without_a_usable_sacdfs_says_why() {
    let v = page(Ok(search(SacdfsState::Unknown)));
    assert_eq!((v.ready, v.status.as_str()), (false, "sacdfs does not answer."));
    assert!(v.note.contains("it did not tell its version in time"), "{}", v.note);
    assert_eq!(v.install.len(), 1);

    let v = page(Ok(SacdfsSearch {
        install: vec![],
        ..search(SacdfsState::Sandboxed)
    }));
    assert!(!v.ready && v.note.contains("Flatpak"));
    assert_eq!((v.install_title, v.install_note), ("", ""));

    let v = page(Err("unexpected error".into()));
    assert!(!v.ready && v.can_check);
    assert_eq!(v.status, "Could not look for sacdfs: unexpected error");
}

#[cfg(unix)]
mod with_a_fake_binary {
    use super::*;
    use dsdbox_core::converters::{Machine, Os, ThisMachine};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// A Linux computer whose only programs are in these folders, its whole `PATH`.
    struct Only(Vec<PathBuf>);

    impl Machine for Only {
        fn os(&self) -> Os {
            Os::Linux
        }
        fn env_dir(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn path_dirs(&self) -> Vec<PathBuf> {
            self.0.clone()
        }
        fn is_program(&self, path: &Path) -> bool {
            self.0.iter().any(|d| path.starts_with(d)) && ThisMachine.is_program(path)
        }
        fn subfolders(&self, _: &Path) -> Vec<PathBuf> {
            Vec::new()
        }
    }

    fn sacdfs(dir: &Path, body: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join("sacdfs");
        std::fs::write(&p, format!("#!/bin/sh\n[ \"$*\" = --version ] || exit 2\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn look(dirs: &[&PathBuf]) -> ViewModel {
        let m = Only(dirs.iter().map(|d| d.to_path_buf()).collect());
        page(Ok(dsdbox_core::sacdfs::search(&m, Duration::from_secs(2))))
    }

    /// One test, not several: a script that is still open for writing in a process another test just forked cannot be
    /// started ("text file busy").
    #[test]
    fn found_too_old_missing() {
        let t = tempfile::tempdir().unwrap();
        let dir = |name: &str| t.path().join(name);
        let (empty, new, old, candidate, silent, broken, slow) = (
            dir("empty"),
            dir("new"),
            dir("old"),
            dir("candidate"),
            dir("silent"),
            dir("broken"),
            dir("slow"),
        );
        std::fs::create_dir(&empty).unwrap();
        sacdfs(&new, "echo 'sacdfs 0.12.0'");
        sacdfs(&old, "echo 'sacdfs 0.9.10'");
        sacdfs(&candidate, "echo 'sacdfs 0.12.0-rc.1'");
        sacdfs(&silent, "");
        sacdfs(&broken, "echo 'sacdfs 0.12.0'; exit 1");
        sacdfs(&slow, "exec sleep 20");

        let v = look(&[&new]);
        assert_eq!((v.ready, v.status.as_str()), (true, "sacdfs 0.12.0 is installed."));
        assert_eq!(v.path, new.join("sacdfs").display().to_string());
        assert!(v.install.is_empty() && v.install_title.is_empty());

        let v = look(&[&old]);
        assert_eq!((v.ready, v.status.as_str()), (false, "sacdfs 0.9.10 is too old."));
        assert_eq!(v.note, "This page needs sacdfs 0.12.0 or later.");
        assert_eq!(v.install_title, "Update sacdfs");
        assert_eq!(look(&[&candidate]).status, "sacdfs 0.12.0-rc.1 is too old.");

        let v = look(&[&empty]);
        assert_eq!((v.ready, v.status.as_str()), (false, "sacdfs is not installed."));
        assert_eq!((v.path.as_str(), v.install_title), ("", "Install sacdfs"));
        assert!(v.install.iter().any(|s| s.command.contains("dnf copr enable")));
        assert!(v.install.iter().any(|s| s.command.contains("apt install sacdfs")));

        for (dir, why) in [
            (&silent, "it did not tell its version"),
            (&broken, "it ended with an error"),
            (&slow, "in time"),
        ] {
            let v = look(&[dir]);
            assert_eq!((v.ready, v.status.as_str()), (false, "sacdfs does not answer."), "{why}");
            assert!(v.note.contains(why), "{}", v.note);
        }

        assert!(look(&[&old, &new]).ready, "an old copy does not hide a newer one");
        assert_eq!(look(&[&old, &silent]).status, "sacdfs 0.9.10 is too old.");
    }
}
