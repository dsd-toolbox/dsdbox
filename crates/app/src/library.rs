//! The Library page: SACD images as folders of tracks, with the user's own sacdfs. It finds sacdfs, says whether it
//! is new enough, shows how to install it, has the form for what sacdfs mounts and how, and mounts and unmounts it.

use dsdbox_core::{InstallStep, MountNeeds, MountPhase, MountSpec, MountStatus, Page, SacdfsOption, SacdfsSearch, SacdfsState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Everything the page knows. Read it through [`view`], change it through [`update`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    looking: bool,
    /// How the last search ended; `None` before the first.
    found: Option<Result<SacdfsSearch, String>>,
    /// What the user set in the form, by field. The other fields have sacdfs's defaults.
    set: BTreeMap<String, String>,
    /// How the last mount is, or how it ended; `None` before the first.
    mount: Option<MountStatus>,
}

impl State {
    /// sacdfs runs.
    fn mounting(&self) -> bool {
        self.mount.as_ref().is_some_and(MountStatus::is_running)
    }
}

/// What the user did, or what came back from the engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Intent {
    /// The page was opened. Looks for sacdfs the first time.
    Open,
    CheckAgain,
    /// A field of the form was changed. Several values of one field are joined with commas, as sacdfs takes them.
    Set {
        field: String,
        value: String,
    },
    /// Mount what the form says. With a folder missing, the form says so instead.
    Mount,
    /// Unmount, or give up a mount that is still starting.
    Unmount,
    /// Not from the user: the answer to an effect.
    Reply(Reply),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Reply {
    /// The answer to `Effect::FindSacdfs`.
    Found(Result<SacdfsSearch, String>),
    /// News of `Effect::Mount`.
    Mount(MountStatus),
}

/// What the front end has to do now.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Effect {
    /// `Core::find_sacdfs`; answer with `Reply::Found`. It can take seconds.
    FindSacdfs,
    /// `Mount::start`; each status it tells is a `Reply::Mount`.
    Mount(MountSpec),
    /// `Mount::stop`; the answer comes through the mount.
    Unmount,
}

/// Applies one intent.
pub fn update(mut state: State, intent: Intent) -> (State, Vec<Effect>) {
    let effect = match intent {
        Intent::Open if state.found.is_none() => look(&mut state),
        Intent::Open => None,
        Intent::CheckAgain => look(&mut state),
        Intent::Reply(Reply::Found(found)) => {
            state.looking = false;
            state.found = Some(found);
            None
        }
        // sacdfs does what the form said when it was started
        Intent::Set { .. } | Intent::Mount if state.mounting() => None,
        Intent::Set { field, value } => {
            if let Some(f) = fields(&state).iter().find(|f| f.id == field) {
                let value = if f.kind == Kind::Folder { value } else { value.trim().into() };
                state.set.insert(field, value);
            }
            None
        }
        Intent::Mount => mount(&mut state),
        Intent::Unmount => match &mut state.mount {
            Some(m) if matches!(m.phase, MountPhase::Starting | MountPhase::Mounted) => {
                m.phase = MountPhase::Stopping;
                Some(Effect::Unmount)
            }
            _ => None,
        },
        Intent::Reply(Reply::Mount(mut status)) => {
            // news from just before it was asked to stop
            if status.is_running() && state.mount.as_ref().is_some_and(|m| m.phase == MountPhase::Stopping) {
                status.phase = MountPhase::Stopping;
            }
            state.mount = Some(status);
            None
        }
    };
    (state, effect.into_iter().collect())
}

fn look(s: &mut State) -> Option<Effect> {
    let start = !s.looking;
    s.looking = true;
    start.then_some(Effect::FindSacdfs)
}

fn mount(s: &mut State) -> Option<Effect> {
    let program = match &s.found {
        Some(Ok(f)) if f.state == SacdfsState::Ready => f.path.clone(),
        _ => return None,
    };
    let Some(arguments) = arguments(s) else {
        // a folder that was never filled in shows its error from now on
        for id in [SOURCE, MOUNTPOINT] {
            s.set.entry(id.into()).or_default();
        }
        return None;
    };
    s.mount = Some(MountStatus::starting());
    Some(Effect::Mount(MountSpec { program, arguments }))
}

/// The page as every front end shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ViewModel {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub check_label: &'static str,
    pub can_check: bool,
    /// sacdfs is there and new enough.
    pub ready: bool,
    /// What was found, in one line.
    pub status: String,
    /// More about it; often empty.
    pub note: String,
    /// The program that was found; empty when there is none.
    pub path: String,
    /// Over the ways to install it; empty when there is nothing to install.
    pub install_title: &'static str,
    pub install: Vec<InstallStep>,
    pub install_note: &'static str,
    /// The form; empty while there is no sacdfs to use it with.
    pub fields: Vec<Field>,
    /// Mounting; `None` while there is no sacdfs to do it with.
    pub mount: Option<MountView>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct MountView {
    /// How it is, in one line.
    pub status: String,
    /// More about it; often empty.
    pub note: String,
    /// It went wrong.
    pub failed: bool,
    /// The one button: `Intent::Unmount` while sacdfs runs, else `Intent::Mount`.
    pub button: &'static str,
    pub can_press: bool,
    pub running: bool,
    /// The last lines sacdfs wrote, oldest first.
    pub log: Vec<String>,
}

/// One field of the form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Field {
    /// The name of the sacdfs option without its dashes, or `source` or `mountpoint`.
    pub id: String,
    pub kind: Kind,
    pub label: &'static str,
    pub hint: &'static str,
    pub value: String,
    /// For `Kind::One` and `Kind::Many`.
    pub choices: Vec<Choice>,
    /// It has no effect with the other settings.
    pub disabled: bool,
    /// What is wrong with the value; empty when nothing is, or when the field was not filled in yet.
    pub error: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A path, typed or picked in the system's folder window.
    Folder,
    Text,
    /// One of `choices`.
    One,
    /// Any of `choices`, or none.
    Many,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// What dsdbox knows about an option of sacdfs. Whether the installed sacdfs has it, its default, and its values if sacdfs
/// lists them, come from sacdfs.
struct Known {
    name: &'static str,
    kind: Kind,
    label: &'static str,
    hint: &'static str,
    /// Values with their labels.
    values: &'static [(&'static str, &'static str)],
}

const KNOWN: [Known; 6] = [
    Known {
        name: "format",
        kind: Kind::One,
        label: "Show the tracks as",
        hint: "",
        values: &[("dsf,wav", "DSF and WAV"), ("dsf", "DSF"), ("wav", "WAV")],
    },
    Known {
        name: "pcm-rate",
        kind: Kind::One,
        label: "WAV sample rate",
        hint: "",
        values: &[("88200", "88.2 kHz"), ("176400", "176.4 kHz"), ("352800", "352.8 kHz")],
    },
    Known {
        name: "pcm-filter",
        kind: Kind::One,
        label: "WAV filter",
        hint: "",
        values: &[("precise", "Precise"), ("fast", "Fast (less processor time)")],
    },
    Known {
        name: "pcm-cutoff",
        kind: Kind::One,
        label: "WAV low-pass",
        hint: "",
        values: &[("30", "30 kHz"), ("40", "40 kHz"), ("wide", "Wide (about 80 kHz)")],
    },
    Known {
        name: "pcm-gain",
        kind: Kind::Text,
        label: "WAV gain (dB)",
        hint: "From -60 to 24. Samples that get too loud are clipped.",
        values: &[],
    },
    Known {
        name: "upsample",
        kind: Kind::Many,
        label: "Also show the stereo tracks upsampled to",
        hint: "A file is made when it is first played, and takes disk space.",
        values: &[("dsd128", "DSD128"), ("dsd256", "DSD256"), ("dsd512", "DSD512")],
    },
];

/// The command line of sacdfs for what the form says, without the program itself; `None` while a field is wrong or missing.
/// Every option is written out, so sacdfs does what the page shows also if its defaults are others.
pub fn arguments(s: &State) -> Option<Vec<String>> {
    let fields = fields(s);
    let mut paths = Vec::new();
    let mut args = Vec::new();
    for f in &fields {
        if f.disabled {
            continue;
        }
        if !problem(f, &fields, cfg!(windows)).is_empty() {
            return None;
        }
        match f.id.as_str() {
            SOURCE | MOUNTPOINT => paths.push(f.value.clone()),
            _ if f.value.is_empty() => {}
            option => args.push(format!("--{option}={}", f.value)),
        }
    }
    (paths.len() == 2).then(|| args.into_iter().chain(paths).collect())
}

const SOURCE: &str = "source";
const MOUNTPOINT: &str = "mountpoint";

/// The form as it stands, without the errors.
fn fields(s: &State) -> Vec<Field> {
    let options = match &s.found {
        Some(Ok(f)) if f.state == SacdfsState::Ready => &f.options,
        _ => return vec![],
    };
    let path = |id: &str, kind, label, hint| Field {
        id: id.into(),
        kind,
        label,
        hint,
        value: s.set.get(id).cloned().unwrap_or_default(),
        choices: vec![],
        disabled: false,
        error: String::new(),
    };
    let mut fields = vec![
        path(
            SOURCE,
            Kind::Folder,
            "Folder with the disc images",
            "Folders in it are searched too.",
        ),
        if cfg!(windows) {
            path(
                MOUNTPOINT,
                Kind::Text,
                "Drive letter for the tracks",
                "One that is free, with its colon: S:",
            )
        } else {
            path(MOUNTPOINT, Kind::Folder, "Folder where the tracks appear", "Take an empty folder.")
        },
    ];
    let known = KNOWN.iter().filter_map(|k| Some((k, options.iter().find(|o| o.name == k.name)?)));
    fields.extend(known.map(|(k, o)| option_field(k, o, s.set.get(k.name))));
    let wav = fields
        .iter()
        .find(|f| f.id == "format")
        .is_none_or(|f| list(&f.value).any(|v| v == "wav"));
    for f in fields.iter_mut().filter(|f| f.id.starts_with("pcm-")) {
        f.disabled = !wav;
    }
    fields
}

fn list(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').filter(|v| !v.is_empty())
}

fn option_field(k: &Known, o: &SacdfsOption, set: Option<&String>) -> Field {
    let value = set.unwrap_or(&o.default).clone();
    let label = |v: &str| {
        k.values
            .iter()
            .find(|(value, _)| *value == v)
            .map_or(v, |(_, label)| *label)
            .to_owned()
    };
    let mut values: Vec<&str> = match o.allowed.is_empty() {
        true => k.values.iter().map(|(v, _)| *v).collect(),
        false => o.allowed.iter().map(String::as_str).collect(),
    };
    if k.kind == Kind::One && !o.default.is_empty() && !values.contains(&o.default.as_str()) {
        values.push(&o.default);
    }
    let selected = |v: &str| match k.kind {
        Kind::Many => list(&value).any(|x| x == v),
        _ => value == v,
    };
    let choices = values.iter().map(|v| Choice {
        value: (*v).into(),
        label: label(v),
        selected: selected(v),
    });
    Field {
        id: k.name.into(),
        kind: k.kind,
        label: k.label,
        hint: k.hint,
        choices: if k.kind == Kind::Text { vec![] } else { choices.collect() },
        disabled: false,
        error: String::new(),
        value,
    }
}

/// What is wrong with the value of `f`; empty when nothing is. What needs a look at the disk is left to sacdfs.
fn problem(f: &Field, all: &[Field], windows: bool) -> &'static str {
    let other = |id: &str| all.iter().find(|o| o.id == id).map_or("", |o| o.value.as_str());
    let offered = |v: &str| f.choices.iter().any(|c| c.value == v);
    match f.id.as_str() {
        SOURCE if f.value.is_empty() => "Choose the folder with your disc images.",
        MOUNTPOINT if f.value.is_empty() && windows => "Choose a drive letter.",
        MOUNTPOINT if f.value.is_empty() => "Choose the folder where the tracks appear.",
        MOUNTPOINT if windows && !is_drive(&f.value) => "Write a letter and a colon, such as S:",
        SOURCE if !is_whole_path(&f.value, windows) => "Write the whole path of the folder.",
        MOUNTPOINT if !windows && !is_whole_path(&f.value, windows) => "Write the whole path of the folder.",
        MOUNTPOINT if holds(&f.value, other(SOURCE), windows) => "The disc images are in there. The tracks need a place of their own.",
        "pcm-gain" => match f.value.parse::<f32>() {
            Ok(db) if (-60.0..=24.0).contains(&db) => "",
            _ => "Write a number from -60 to 24.",
        },
        "pcm-cutoff" if f.value == "wide" && other("pcm-rate") == "88200" => "Wide needs a sample rate of 176.4 or 352.8 kHz.",
        _ => match f.kind {
            Kind::One if !offered(&f.value) => "Choose one of the list.",
            Kind::Many if !list(&f.value).all(offered) => "Choose from the list.",
            _ => "",
        },
    }
}

fn is_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

fn is_whole_path(path: &str, windows: bool) -> bool {
    if !windows {
        return path.starts_with('/');
    }
    let share = path.strip_prefix(r"\\").is_some_and(|p| !p.is_empty());
    share || path.get(..2).is_some_and(is_drive) && matches!(path.as_bytes().get(2), Some(b'\\' | b'/'))
}

/// Whether `inner` is `folder` or lies in it, by their names alone.
fn holds(folder: &str, inner: &str, windows: bool) -> bool {
    let parts = |path: &str| -> Vec<String> {
        let path = if windows {
            path.replace('\\', "/").to_lowercase()
        } else {
            path.to_owned()
        };
        path.split('/').filter(|p| !p.is_empty() && *p != ".").map(String::from).collect()
    };
    !inner.is_empty() && parts(inner).starts_with(&parts(folder))
}

pub fn view(s: &State) -> ViewModel {
    let mut v = ViewModel {
        title: Page::Library.title(),
        subtitle: Page::Library.subtitle(),
        check_label: if s.looking { "Checking…" } else { "Check again" },
        can_check: !s.looking,
        ready: false,
        status: "Looking for sacdfs…".into(),
        note: String::new(),
        path: String::new(),
        install_title: "",
        install: vec![],
        install_note: "",
        fields: fields(s),
        mount: None,
    };
    let errors: Vec<_> = v.fields.iter().map(|f| problem(f, &v.fields, cfg!(windows))).collect();
    for (f, error) in v.fields.iter_mut().zip(errors) {
        if !f.disabled && (!f.value.is_empty() || s.set.contains_key(&f.id)) {
            f.error = error.into();
        }
        f.disabled |= s.mounting();
    }
    let ready = matches!(&s.found, Some(Ok(f)) if f.state == SacdfsState::Ready);
    if ready || s.mounting() {
        v.mount = Some(mount_view(s));
    }
    let f = match &s.found {
        None => return v,
        Some(Err(e)) => {
            v.status = format!("Could not look for sacdfs: {e}");
            return v;
        }
        Some(Ok(f)) => f,
    };
    v.path = f.path.clone();
    v.install = f.install.clone();
    let (version, minimum) = (&f.version, &f.minimum);
    (v.status, v.note) = match f.state {
        SacdfsState::Ready => (format!("sacdfs {version} is installed."), String::new()),
        SacdfsState::TooOld => (
            format!("sacdfs {version} is too old."),
            format!("This page needs sacdfs {minimum} or later."),
        ),
        SacdfsState::Missing => (
            "sacdfs is not installed.".into(),
            format!("sacdfs is a separate free program. This page needs sacdfs {minimum} or later."),
        ),
        SacdfsState::Unknown => (
            "sacdfs does not answer.".into(),
            format!("It was found, but {}. This page needs sacdfs {minimum} or later.", f.problem),
        ),
        SacdfsState::Sandboxed => (
            "This package of dsdbox cannot use sacdfs.".into(),
            "The Flatpak runs in a sandbox and does not see the programs installed on the system. Use one of the other packages for this page."
                .into(),
        ),
    };
    v.ready = ready;
    if v.ready {
        v.install.clear();
    }
    if !v.install.is_empty() {
        v.install_title = if f.state == SacdfsState::TooOld {
            "Update sacdfs"
        } else {
            "Install sacdfs"
        };
        v.install_note = "Then press Check again. If sacdfs is still too old then, its package source does not have the new version yet: \
                          take the file from the sacdfs release page.";
    }
    v
}

fn mount_view(s: &State) -> MountView {
    let at = s.set.get(MOUNTPOINT).map_or("", String::as_str);
    let phase = s.mount.as_ref().map(|m| m.phase);
    let (status, note) = match &s.mount {
        None => ("Not mounted.", String::new()),
        Some(m) => match m.phase {
            MountPhase::Starting => (
                "Starting sacdfs…",
                "It reads the disc images first. With many of them this can take minutes.".into(),
            ),
            MountPhase::Mounted => ("Mounted.", format!("The tracks are in {at} until you unmount them or quit dsdbox.")),
            MountPhase::Stopping => (
                "Unmounting…",
                "This takes some seconds while a player still has a file open.".into(),
            ),
            MountPhase::Stopped if m.forced => ("Not mounted.", "sacdfs did not stop in time and was ended by force.".into()),
            MountPhase::Stopped => ("Not mounted.", String::new()),
            MountPhase::Failed => {
                let status = if m.was_mounted {
                    "sacdfs has stopped by itself."
                } else {
                    "sacdfs could not mount the folder."
                };
                (status, why(m.needs).into())
            }
        },
    };
    MountView {
        status: status.into(),
        note,
        failed: phase == Some(MountPhase::Failed),
        button: match phase {
            Some(MountPhase::Starting) => "Cancel",
            Some(MountPhase::Mounted | MountPhase::Stopping) => "Unmount",
            _ => "Mount",
        },
        can_press: phase != Some(MountPhase::Stopping),
        running: s.mounting(),
        log: s.mount.as_ref().map_or_else(Vec::new, |m| m.log.clone()),
    }
}

fn why(needs: Option<MountNeeds>) -> &'static str {
    match needs {
        Some(MountNeeds::Fuse) => {
            "sacdfs needs FUSE, which this system lacks. Install the package fuse3. If /dev/fuse is still missing then, run: sudo modprobe fuse"
        }
        Some(MountNeeds::WinFsp) => "sacdfs needs WinFsp, which is not installed. Run: winget install WinFsp.WinFsp",
        None => "Its last lines below say why.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_judged_as_their_system_writes_them() {
        for (path, windows, want) in [
            ("/music/iso", false, true),
            ("music/iso", false, false),
            ("~/iso", false, false),
            (r"D:\Music", true, true),
            ("D:/Music", true, true),
            (r"\\nas\isos", true, true),
            ("D:", true, false),
            ("D:Music", true, false),
            (r"\Music", true, false),
            ("é:/x", true, false),
        ] {
            assert_eq!(is_whole_path(path, windows), want, "{path}");
        }
        for (path, want) in [
            ("S:", true),
            ("s:", true),
            ("S", false),
            (r"S:\", false),
            ("5:", false),
            ("", false),
        ] {
            assert_eq!(is_drive(path), want, "{path}");
        }
    }

    #[test]
    fn the_tracks_cannot_hide_the_images() {
        for (folder, inner, windows, want) in [
            ("/music", "/music", false, true),
            ("/music/", "/music/iso", false, true),
            ("/", "/music", false, true),
            ("/music/iso/tracks", "/music/iso", false, false),
            ("/mus", "/music", false, false),
            ("/Music", "/music", false, false),
            ("s:", r"S:\iso", true, true),
            ("S:", r"D:\iso", true, false),
            ("/music", "", false, false),
        ] {
            assert_eq!(holds(folder, inner, windows), want, "{folder} {inner}");
        }
    }
}
