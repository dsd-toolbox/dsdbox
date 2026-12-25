//! Drives the Library page the way a front end does. The programs it finds are made up: shell scripts in a folder that
//! is the whole computer.

use dsdbox_app::library::{arguments, update, view, Effect, Field, Intent, LoginView, MountView, Reply, State, ViewModel};
use dsdbox_core::{sacdfs, MountNeeds, MountPhase, MountSpec, MountStatus, SacdfsOption, SacdfsSearch, SacdfsState};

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
    assert_eq!(app.send(Intent::Open), [Effect::FindSacdfs, Effect::ReadLogin]);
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
        options: vec![],
    }
}

/// What sacdfs 0.12.3 prints for `--help-json`.
const HELP: &str = include_str!("../../../testdata/sacdfs-help.json");
#[cfg(not(windows))]
const PATHS: [&str; 2] = ["/music/iso", "/music/tracks"];
#[cfg(windows)]
const PATHS: [&str; 2] = [r"D:\iso", "S:"];

impl App {
    /// The page with a sacdfs that has these options.
    fn with(options: Vec<SacdfsOption>) -> App {
        let mut app = App(State::default());
        let ready = search(SacdfsState::Ready);
        app.send(Intent::Reply(Reply::Found(Ok(SacdfsSearch { options, ..ready }))));
        app
    }
    /// The same with both paths filled in.
    fn filled(options: Vec<SacdfsOption>) -> App {
        let mut app = App::with(options);
        app.set("source", PATHS[0]);
        app.set("mountpoint", PATHS[1]);
        app
    }
    fn set(&mut self, field: &str, value: &str) -> Field {
        let (field, value) = (field.to_string(), value.to_string());
        assert_eq!(
            self.send(Intent::Set {
                field: field.clone(),
                value
            }),
            []
        );
        self.field(&field)
    }
    fn field(&self, id: &str) -> Field {
        self.view()
            .fields
            .into_iter()
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("no field {id}"))
    }
    fn arguments(&self) -> Option<Vec<String>> {
        arguments(&self.0)
    }
}

fn printed() -> Vec<SacdfsOption> {
    sacdfs::options_in(HELP).unwrap()
}

/// The options of sacdfs that the page leaves out on purpose.
const NOT_ON_THE_PAGE: &[&str] = &[
    // what the mount process of the page decides itself
    "foreground",
    "log-file",
    "verbose",
    "allow-other",
    // tags, and which files of a disc or folder are shown: not asked for yet
    "tags",
    "musicbrainz",
    "acoustid-budget",
    "pauses",
    "areas",
    "flatten",
    "sidecars",
    "no-multichannel-album-suffix",
    // caches and tuning: the defaults fit a desktop
    "index-cache",
    "upsample-cache",
    "upsample-cache-gb",
    "upsample-keep-free-gb",
    "upsample-wait",
    "upsample-renders",
    "threads",
    "cache-mb",
    "listing-mb",
    "start-burst",
    "start-burst-secs",
    "max-open-images",
    "request-timeout",
    "stop-grace",
    // old spellings
    "lookup-name",
    "lookup-durations",
    "no-allow-other",
    "no-index-cache",
];

/// To take a newer sacdfs: `sacdfs --help-json > testdata/sacdfs-help.json`. An option that is new, or gone, fails here.
#[test]
fn every_option_of_sacdfs_is_on_the_page_or_left_out_on_purpose() {
    let page: Vec<String> = App::with(printed()).view().fields.into_iter().map(|f| f.id).collect();
    let mut decided: Vec<&str> = page
        .iter()
        .map(String::as_str)
        .filter(|f| !["source", "mountpoint"].contains(f))
        .collect();
    assert_eq!(decided, ["format", "pcm-rate", "pcm-filter", "pcm-cutoff", "pcm-gain", "upsample"]);
    decided.extend(NOT_ON_THE_PAGE);
    let options = printed();
    let mut there: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
    decided.sort_unstable();
    there.sort_unstable();
    assert_eq!(there, decided);
}

#[test]
fn the_form_is_there_when_sacdfs_is_and_starts_with_its_defaults() {
    for state in [
        SacdfsState::TooOld,
        SacdfsState::Missing,
        SacdfsState::Unknown,
        SacdfsState::Sandboxed,
    ] {
        assert_eq!(page(Ok(search(state))).fields, []);
    }
    let app = App::with(printed());
    for (id, value) in [
        ("source", ""),
        ("mountpoint", ""),
        ("format", "dsf,wav"),
        ("pcm-rate", "176400"),
        ("pcm-filter", "precise"),
        ("pcm-cutoff", "40"),
        ("pcm-gain", "0"),
        ("upsample", ""),
    ] {
        let f = app.field(id);
        assert_eq!((f.value.as_str(), f.error.as_str(), f.disabled), (value, "", false), "{id}");
        let selected: Vec<_> = f.choices.iter().filter(|c| c.selected).map(|c| c.value.as_str()).collect();
        let one = !f.choices.is_empty() && !value.is_empty();
        assert_eq!(selected, if one { vec![value] } else { vec![] }, "{id}");
    }
    assert_eq!(app.arguments(), None, "the folders are missing");
}

#[test]
fn the_form_follows_the_options_that_sacdfs_reports() {
    let mut options = printed();
    options.retain(|o| o.name != "pcm-filter");
    for o in &mut options {
        match o.name.as_str() {
            "pcm-rate" => o.default = "705600".into(),
            "upsample" => o.allowed = vec!["dsd128".into(), "dsd1024".into()],
            _ => {}
        }
    }
    let app = App::with(options);
    assert!(app.view().fields.iter().all(|f| f.id != "pcm-filter"));
    let rate = app.field("pcm-rate");
    let last = rate.choices.last().unwrap();
    assert_eq!((last.label.as_str(), last.selected, rate.error.as_str()), ("705600", true, ""));
    let labels: Vec<_> = app.field("upsample").choices.into_iter().map(|c| c.label).collect();
    assert_eq!(labels, ["DSD128", "dsd1024"]);
}

#[test]
fn each_field_is_checked() {
    let mut app = App::filled(printed());
    let good = app.arguments();
    assert!(good.is_some());
    for (field, bad, fine) in [
        ("source", vec!["", "music/iso"], PATHS[0]),
        ("mountpoint", vec!["", "tracks"], PATHS[1]),
        ("format", vec!["", "flac", "dsf,flac"], "wav"),
        ("pcm-rate", vec!["", "44100"], "88200"),
        ("pcm-filter", vec!["", "slow"], "fast"),
        ("pcm-cutoff", vec!["", "50"], "30"),
        ("pcm-gain", vec!["", "loud", "-60.5", "24.1", "nan", "inf", "1,5"], " -6.5 "),
        ("upsample", vec!["dsd64", "dsd128,dsd1024"], "dsd128,dsd512"),
    ] {
        for value in bad {
            assert_ne!(app.set(field, value).error, "", "{field}={value}");
            assert_eq!(app.arguments(), None, "{field}={value}");
        }
        assert_eq!(app.set(field, fine).error, "", "{field}={fine}");
        assert!(app.arguments().is_some(), "{field}={fine}");
    }
    for edge in ["-60", "24", "+3"] {
        assert_eq!(app.set("pcm-gain", edge).error, "", "{edge}");
    }
}

#[test]
fn fields_are_checked_against_each_other() {
    let mut app = App::filled(printed());
    app.set("mountpoint", if cfg!(windows) { "D:" } else { "/music" });
    assert!(app.field("mountpoint").error.contains("place of their own"));
    app.set("mountpoint", PATHS[1]);

    assert_eq!(app.set("pcm-cutoff", "wide").error, "");
    app.set("pcm-rate", "88200");
    assert_ne!(app.field("pcm-cutoff").error, "");
    assert_eq!(app.arguments(), None);
    // without WAV files their options do not count
    app.set("format", "dsf");
    let cutoff = app.field("pcm-cutoff");
    assert_eq!((cutoff.disabled, cutoff.error.as_str()), (true, ""));
    assert_eq!(app.arguments().unwrap(), ["--format=dsf", PATHS[0], PATHS[1]]);
}

#[test]
fn the_fields_become_the_options_of_sacdfs() {
    let mut app = App::filled(printed());
    app.set("pcm-gain", "-6");
    app.set("upsample", "dsd128,dsd256");
    let want = [
        "--format=dsf,wav",
        "--pcm-rate=176400",
        "--pcm-filter=precise",
        "--pcm-cutoff=40",
        "--pcm-gain=-6",
        "--upsample=dsd128,dsd256",
        PATHS[0],
        PATHS[1],
    ];
    assert_eq!(app.arguments().unwrap(), want);
    // looking again keeps what was filled in
    app.send(Intent::CheckAgain);
    app.send(Intent::Reply(Reply::Found(Ok(search(SacdfsState::Missing)))));
    assert_eq!(app.arguments(), None);
    let options = printed();
    app.send(Intent::Reply(Reply::Found(Ok(SacdfsSearch {
        options,
        ..search(SacdfsState::Ready)
    }))));
    assert_eq!(app.arguments().unwrap(), want);
    app.send(Intent::Set {
        field: "threads".into(),
        value: "1".into(),
    });
    assert_eq!(app.arguments().unwrap(), want, "only the fields of the page can be set");
}

#[test]
fn it_looks_once_by_itself_and_again_when_asked() {
    let mut app = App(State::default());
    assert_eq!(app.send(Intent::Open), [Effect::FindSacdfs, Effect::ReadLogin]);
    let v = app.view();
    assert_eq!((v.status.as_str(), v.can_check), ("Looking for sacdfs…", false));
    assert_eq!(app.send(Intent::Open), [], "a search is under way");
    assert_eq!(app.send(Intent::CheckAgain), [], "a search is under way");
    app.send(Intent::Reply(Reply::Found(Ok(search(SacdfsState::Missing)))));
    app.send(Intent::Reply(Reply::Login(Ok(None))));
    assert!(app.view().can_check);
    assert_eq!(app.send(Intent::Open), [], "it has looked");
    assert_eq!(app.send(Intent::CheckAgain), [Effect::FindSacdfs, Effect::ReadLogin]);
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

impl App {
    fn mount(&self) -> MountView {
        self.view().mount.expect("mounting is offered")
    }
    fn told(&mut self, status: MountStatus) -> MountView {
        assert_eq!(self.send(Intent::Reply(Reply::Mount(status))), []);
        self.mount()
    }
}

fn mount_status(phase: MountPhase) -> MountStatus {
    MountStatus {
        phase,
        log: vec!["sacdfs: a line".into()],
        ..MountStatus::starting()
    }
}

#[test]
fn it_mounts_what_the_form_says_and_unmounts() {
    let mut app = App::filled(printed());
    let m = app.mount();
    assert_eq!((m.status.as_str(), m.button, m.can_press), ("Not mounted.", "Mount", true));
    assert_eq!(app.send(Intent::Unmount), [], "nothing is mounted");
    let spec = MountSpec {
        program: "/usr/bin/sacdfs".into(),
        arguments: app.arguments().unwrap(),
    };
    assert_eq!(app.send(Intent::Mount), [Effect::Mount(spec)]);
    let m = app.mount();
    assert_eq!((m.status.as_str(), m.button, m.running), ("Starting sacdfs…", "Cancel", true));
    assert_eq!(app.send(Intent::Mount), [], "it runs already");

    let m = app.told(mount_status(MountPhase::Mounted));
    assert_eq!((m.status.as_str(), m.button, m.running), ("Mounted.", "Unmount", true));
    assert!(m.note.contains(PATHS[1]), "{}", m.note);
    assert_eq!(m.log, ["sacdfs: a line"]);
    // the form shows what is mounted
    assert!(app.view().fields.iter().all(|f| f.disabled));
    assert_eq!(app.set("mountpoint", "/other").value, PATHS[1]);

    assert_eq!(app.send(Intent::Unmount), [Effect::Unmount]);
    let m = app.told(mount_status(MountPhase::Mounted));
    assert_eq!((m.status.as_str(), m.can_press), ("Unmounting…", false), "old news");
    assert_eq!(app.send(Intent::Unmount), []);
    let m = app.told(mount_status(MountPhase::Stopped));
    assert_eq!((m.status.as_str(), m.note.as_str(), m.button), ("Not mounted.", "", "Mount"));
    assert!(m.can_press && !m.running && !app.field("source").disabled);
    let forced = MountStatus {
        forced: true,
        ..mount_status(MountPhase::Stopped)
    };
    assert!(app.told(forced).note.contains("by force"));
    assert!(matches!(app.send(Intent::Mount)[..], [Effect::Mount(_)]), "and again");
    assert_eq!(app.mount().log, [""; 0], "with a new log");
}

#[test]
fn mounting_asks_for_the_folders_first() {
    let mut app = App::with(printed());
    assert_eq!(app.field("source").error, "");
    assert_eq!(app.send(Intent::Mount), []);
    assert_eq!(app.mount().status, "Not mounted.");
    for id in ["source", "mountpoint"] {
        assert_ne!(app.field(id).error, "", "{id}");
    }
}

#[test]
fn a_mount_that_failed_says_why() {
    for (needs, was_mounted, status, note) in [
        (None, false, "sacdfs could not mount the folder.", "last lines"),
        (Some(MountNeeds::Fuse), false, "sacdfs could not mount the folder.", "fuse3"),
        (
            Some(MountNeeds::WinFsp),
            false,
            "sacdfs could not mount the folder.",
            "WinFsp.WinFsp",
        ),
        (None, true, "sacdfs has stopped by itself.", "last lines"),
    ] {
        let mut app = App::filled(printed());
        app.send(Intent::Mount);
        let m = app.told(MountStatus {
            needs,
            was_mounted,
            ..mount_status(MountPhase::Failed)
        });
        assert_eq!((m.status.as_str(), m.failed, m.button, m.running), (status, true, "Mount", false));
        assert!(m.note.contains(note), "{}", m.note);
        assert_eq!(m.log, ["sacdfs: a line"]);
    }
}

#[test]
fn mounting_needs_sacdfs_but_unmounting_does_not() {
    assert_eq!(page(Ok(search(SacdfsState::Missing))).mount, None);
    let mut app = App::filled(printed());
    app.send(Intent::Mount);
    app.told(mount_status(MountPhase::Mounted));
    app.send(Intent::CheckAgain);
    app.send(Intent::Reply(Reply::Found(Ok(search(SacdfsState::Missing)))));
    assert_eq!(app.mount().button, "Unmount");
    assert_eq!(app.send(Intent::Unmount), [Effect::Unmount]);
    app.send(Intent::Reply(Reply::Mount(mount_status(MountPhase::Stopped))));
    assert_eq!(app.view().mount, None);
    assert_eq!(app.send(Intent::Mount), []);
}

impl App {
    fn login(&self) -> LoginView {
        self.view().login.expect("the option is there")
    }
    fn set_at_login(&mut self, answer: Result<Option<MountSpec>, String>) -> LoginView {
        assert_eq!(self.send(Intent::Reply(Reply::Login(answer))), []);
        self.login()
    }
}

#[test]
fn it_mounts_at_login_what_the_form_says_until_it_is_switched_off() {
    let mut app = App::filled(printed());
    assert!(!app.login().can_change);
    assert_eq!(app.send(Intent::AtLogin(true)), [], "the system has not said yet what is set");
    let l = app.set_at_login(Ok(None));
    assert_eq!((l.on, l.can_change, l.note.as_str(), l.error.as_str()), (false, true, "", ""));

    let spec = MountSpec {
        program: "/usr/bin/sacdfs".into(),
        arguments: app.arguments().unwrap(),
    };
    assert_eq!(app.send(Intent::AtLogin(true)), [Effect::SetLogin(Some(spec.clone()))]);
    assert!(!app.login().on && !app.login().can_change, "not before the system has it");
    assert_eq!(app.send(Intent::AtLogin(false)), [], "one change at a time");
    let l = app.set_at_login(Ok(Some(spec.clone())));
    assert!(l.on && l.can_change);
    assert!(
        PATHS.iter().all(|p| l.note.contains(p)) && !l.note.contains("off and on"),
        "{}",
        l.note
    );
    assert_eq!(app.mount().status, "Not mounted.", "from the next login on");
    app.set("format", "dsf");
    assert!(app.login().note.contains("off and on"), "{}", app.login().note);

    // it can be switched off without sacdfs
    app.send(Intent::Reply(Reply::Found(Ok(search(SacdfsState::Missing)))));
    assert!(app.login().on);
    assert_eq!(app.send(Intent::AtLogin(false)), [Effect::SetLogin(None)]);
    app.send(Intent::Reply(Reply::Login(Ok(None))));
    assert_eq!(app.view().login, None);
    assert_eq!(app.send(Intent::AtLogin(true)), [], "nothing to start");
}

#[test]
fn mounting_at_login_asks_for_the_folders_first() {
    let mut app = App::with(printed());
    app.set_at_login(Ok(None));
    assert_eq!(app.send(Intent::AtLogin(true)), []);
    assert!(app.login().can_change && !app.login().on);
    assert_ne!(app.field("source").error, "");
}

#[test]
fn a_change_at_login_that_failed_says_why_and_keeps_the_old_one() {
    let mut app = App::filled(printed());
    let rewritten = MountSpec {
        program: String::new(),
        arguments: vec![],
    };
    let l = app.set_at_login(Ok(Some(rewritten)));
    assert!(l.on && l.note.contains("not as dsdbox has set it"), "{}", l.note);
    assert_eq!(app.send(Intent::AtLogin(false)), [Effect::SetLogin(None)]);
    let l = app.set_at_login(Err("permission denied".into()));
    assert!(l.on && l.can_change && l.error.contains("permission denied"));
    app.send(Intent::AtLogin(false));
    assert_eq!(app.set_at_login(Ok(None)).error, "");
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
        let help = dir.join("help.json");
        let script = format!(
            "#!/bin/sh\n[ \"$*\" = --help-json ] && exec cat '{}'\n[ \"$*\" = --version ] || exit 2\n{body}\n",
            help.display()
        );
        std::fs::write(&p, script).unwrap();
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

        // without a document to print, as sacdfs-nfs and sacdfs-win, the options are the ones dsdbox knows
        let rate = |v: &ViewModel| v.fields.iter().find(|f| f.id == "pcm-rate").unwrap().value.clone();
        assert_eq!((v.fields.len(), rate(&v)), (8, "176400".into()));
        std::fs::write(new.join("help.json"), HELP.replace("\"176400\"", "\"88200\"")).unwrap();
        assert_eq!(rate(&look(&[&new])), "88200", "its own default");

        let v = look(&[&old]);
        assert_eq!(v.fields, []);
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
