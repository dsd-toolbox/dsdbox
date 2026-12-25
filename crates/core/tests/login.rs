//! The entry that mounts at login, written for the system the test runs on into a folder of its own (on Windows also into
//! a registry key of its own).

use dsdbox_core::{LoginEntry, MountSpec};

fn spec(source: &str) -> MountSpec {
    MountSpec {
        program: std::env::current_exe().unwrap().display().to_string(),
        arguments: vec!["--format=dsf".into(), source.into(), "/my tracks".into()],
    }
}

#[test]
fn an_entry_is_written_and_nothing_remains_when_it_is_removed() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("not there yet");
    let key = format!(r"Software\dsdbox-test-{}", std::process::id());
    let entry = LoginEntry::in_folder(&folder, &key);
    assert_eq!(entry.read().unwrap(), None);
    entry.remove().unwrap(); // nothing to do
    entry.start().unwrap(); // nothing to start

    for source in ["/music/50% é & \"x\" $a\\b", "/other"] {
        entry.write(&spec(source)).unwrap();
        assert_eq!(entry.read().unwrap(), Some(spec(source)));
    }
    assert!(entry.write(&spec("/two\nlines")).is_err());
    assert_eq!(entry.read().unwrap(), Some(spec("/other")), "the old one stays");

    let files = || -> Vec<_> { std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()).collect() };
    let written = files();
    assert_eq!(written.len(), 1, "{written:?}");
    let name = written[0].file_name().unwrap().to_str().unwrap();
    if cfg!(target_os = "linux") {
        assert_eq!(name, "dsdbox-library.desktop");
    }
    #[cfg(target_os = "macos")]
    {
        assert_eq!(name, "io.github.dsd_toolbox.dsdbox.library.plist");
        let lint = std::process::Command::new("plutil").arg("-lint").arg(&written[0]).status().unwrap();
        assert!(lint.success());
    }
    #[cfg(windows)]
    {
        assert_eq!(name, "mount-at-login.json");
        let value = reg(&["query", &format!(r"HKCU\{key}"), "/v", "dsdbox Library"]).expect("the value is there");
        assert!(value.contains("--mount-at-login"), "{value}");
    }

    entry.remove().unwrap();
    assert_eq!(files(), [""; 0].map(std::path::PathBuf::from));
    assert_eq!(entry.read().unwrap(), None);
    #[cfg(windows)]
    {
        let key = format!(r"HKCU\{key}");
        let value = reg(&["query", &key, "/v", "dsdbox Library"]);
        reg(&["delete", &key, "/f"]).expect("the empty key of the test goes");
        assert_eq!(value, None);
    }
}

/// What the system's own tool prints; `None` when it fails.
#[cfg(windows)]
fn reg(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("reg.exe").args(args).output().unwrap();
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
