//! Finds the sacdfs the user has installed, asks it for its version and its options, and compares the version with the
//! oldest one dsdbox works with. dsdbox does not contain sacdfs: when it is missing, the shells show how to install it.

use crate::converters::{program_files_dirs, run, usual_dirs, version_in, InstallStep, Machine, Os, ProbeDir, Ran};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The oldest sacdfs dsdbox works with: the first with `--help-json`, which the Library page's options come from.
pub const MIN_VERSION: Version = Version(0, 12, 0);

/// How long sacdfs may take to tell its version. The first start of a new program can be slow (macOS and Windows scan it).
pub const VERSION_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(pub u32, pub u32, pub u32);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// `1.2.3`, and whether it is the release itself: `1.2.3-rc.1` comes before it.
fn parse(text: &str) -> Option<(Version, bool)> {
    let text = text.split('+').next()?;
    let (numbers, release) = text.split_once('-').map_or((text, true), |(n, _)| (n, false));
    let mut n = numbers.split('.').map(|p| p.parse().ok());
    let version = Version(n.next()??, n.next()??, n.next()??);
    n.next().is_none().then_some((version, release))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SacdfsState {
    Ready,
    TooOld,
    Missing,
    /// It is there, but did not tell its version (see `problem`).
    Unknown,
    /// This is a Flatpak, which does not see the programs of the system.
    Sandboxed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SacdfsSearch {
    pub state: SacdfsState,
    /// The program that was found; empty when there is none.
    pub path: String,
    /// Empty when it is not known.
    pub version: String,
    /// The oldest version that will do.
    pub minimum: String,
    /// Why the version is not known; empty otherwise.
    pub problem: String,
    /// How to install or update it on this system.
    pub install: Vec<InstallStep>,
    /// What can be set when it mounts; empty unless it is `Ready`.
    pub options: Vec<SacdfsOption>,
}

/// An option of the sacdfs command line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SacdfsOption {
    /// The long name, without the dashes.
    pub name: String,
    /// Empty when there is none.
    pub default: String,
    /// The values it takes, if sacdfs lists them.
    pub allowed: Vec<String>,
}

/// The program that mounts: sacdfs has one for each system's way of doing it (FUSE, NFS, WinFsp).
fn program(os: Os) -> &'static str {
    match os {
        Os::Linux => "sacdfs",
        Os::MacOs => "sacdfs-nfs",
        Os::Windows => "sacdfs-win.exe",
    }
}

/// Every sacdfs on this computer, each once: in `PATH` first on Linux, in the usual install folders first elsewhere.
pub fn installed(m: &dyn Machine) -> Vec<PathBuf> {
    let home = |parts: &[&str]| m.env_dir("HOME").map(|h| parts.iter().fold(h, |d, p| d.join(p)));
    let mut dirs = usual_dirs(m);
    match m.os() {
        Os::Linux => {
            dirs.extend(m.path_dirs());
            // A desktop session's PATH may lack the folders of `install.sh` and of the guide for one user.
            dirs.extend(["/usr/local/bin", "/usr/bin"].map(PathBuf::from));
            dirs.extend(home(&[".local", "bin"]));
        }
        Os::MacOs => {
            // The guide unpacks each release into a folder of its own in ~/sacdfs. The newest first.
            let release = |d: &PathBuf| {
                let name = d.file_name()?.to_str()?.strip_prefix("sacdfs-")?;
                parse(name.split('-').next()?)
            };
            let mut unpacked = home(&["sacdfs"]).map(|d| m.subfolders(&d)).unwrap_or_default();
            unpacked.retain(|d| release(d).is_some());
            unpacked.sort_by_key(|d| std::cmp::Reverse(release(d)));
            dirs.extend(unpacked);
            dirs.extend(m.path_dirs());
        }
        Os::Windows => {
            // The setup program, then the two places of the guide for the zip.
            dirs.extend(program_files_dirs(m, "sacdfs"));
            dirs.extend(m.env_dir("LOCALAPPDATA").map(|d| d.join("Programs").join("sacdfs")));
            dirs.extend(m.env_dir("ProgramFiles"));
            dirs.extend(m.path_dirs());
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for p in dirs.into_iter().map(|d| d.join(program(m.os()))) {
        if !found.contains(&p) && m.is_program(&p) {
            found.push(p);
        }
    }
    found
}

/// Looks for sacdfs. An old copy does not hide a newer one in another folder: the first that will do is taken, else the
/// first of all. It starts programs and waits for them: call it off the UI thread.
pub fn search(m: &dyn Machine, limit: Duration) -> SacdfsSearch {
    let nothing = |state| SacdfsSearch {
        state,
        path: String::new(),
        version: String::new(),
        minimum: MIN_VERSION.to_string(),
        problem: String::new(),
        install: install_help(m.os()),
        options: Vec::new(),
    };
    if m.sandboxed() {
        return SacdfsSearch {
            install: Vec::new(), // it would not be seen
            ..nothing(SacdfsState::Sandboxed)
        };
    }
    let mut first = None;
    for path in installed(m) {
        let (state, version, problem) = match ask_version(&path, limit) {
            Ok((v, text)) if v >= (MIN_VERSION, true) => (SacdfsState::Ready, text, String::new()),
            Ok((_, text)) => (SacdfsState::TooOld, text, String::new()),
            Err(e) => (SacdfsState::Unknown, String::new(), e),
        };
        let options = match state {
            SacdfsState::Ready => ask_options(&path, limit).unwrap_or_else(known_options),
            _ => Vec::new(),
        };
        let this = SacdfsSearch {
            options,
            path: path.display().to_string(),
            version,
            problem,
            ..nothing(state)
        };
        if state == SacdfsState::Ready {
            return this;
        }
        first.get_or_insert(this);
    }
    first.unwrap_or_else(|| nothing(SacdfsState::Missing))
}

fn ask_version(program: &Path, limit: Duration) -> Result<((Version, bool), String), String> {
    let own = ProbeDir::new().map_err(|e| format!("no temporary folder could be made ({e})"))?;
    match run(program, &["--version".into()], &own.dir, limit) {
        Ran::Ended { ok: true, out } => {
            let text = version_in(&out);
            parse(&text).map(|v| (v, text)).ok_or("it did not tell its version".into())
        }
        Ran::Ended { ok: false, .. } => Err("it ended with an error when asked for its version".into()),
        Ran::TimedOut => Err("it did not tell its version in time".into()),
        Ran::NotStarted(e) => Err(format!("it could not be started: {e}")),
    }
}

/// The options as `--help-json` gives them; `None` when the program does not have it.
fn ask_options(program: &Path, limit: Duration) -> Option<Vec<SacdfsOption>> {
    let own = ProbeDir::new().ok()?;
    match run(program, &["--help-json".into()], &own.dir, limit) {
        Ran::Ended { ok: true, out } => options_in(&out),
        _ => None,
    }
}

/// Reads the document of `sacdfs --help-json`; `None` when its layout is not the one dsdbox knows.
pub fn options_in(json: &str) -> Option<Vec<SacdfsOption>> {
    let doc: serde_json::Value = serde_json::from_str(json).ok()?;
    if doc["schema"] != 1 {
        return None;
    }
    let option = |o: &serde_json::Value| {
        let allowed = o["allowed_values"].as_array().into_iter().flatten();
        Some(SacdfsOption {
            name: o["long"].as_str()?.into(), // SOURCE and MOUNTPOINT have none
            default: o["default"].as_str().unwrap_or_default().into(),
            allowed: allowed.filter_map(|v| v.as_str().map(String::from)).collect(),
        })
    };
    let options: Vec<_> = doc["options"].as_array()?.iter().filter_map(option).collect();
    (!options.is_empty()).then_some(options)
}

/// The options that the Library page sets, as every sacdfs from `MIN_VERSION` on has them: for `sacdfs-nfs` and
/// `sacdfs-win`, which take the same ones but do not have `--help-json`.
pub fn known_options() -> Vec<SacdfsOption> {
    [
        ("format", "dsf,wav"),
        ("pcm-rate", "176400"),
        ("pcm-filter", "precise"),
        ("pcm-cutoff", "40"),
        ("pcm-gain", "0"),
        ("upsample", ""),
    ]
    .map(|(name, default)| SacdfsOption {
        name: name.into(),
        default: default.into(),
        allowed: Vec::new(),
    })
    .into()
}

/// How to install or update sacdfs on a system; `docs/library.md` has the same with more words. dsdbox runs none of it.
pub fn install_help(os: Os) -> Vec<InstallStep> {
    let steps: &[(&str, &str)] = match os {
        Os::Windows => &[
            (
                "Setup program (the file ending in windows-setup.exe; it installs WinFsp too)",
                "https://github.com/dsd-toolbox/sacdfs/releases/latest",
            ),
            (
                "Guide",
                "https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/windows.md",
            ),
        ],
        // No Homebrew formula exists yet (dsd-toolbox/sacdfs issue 706); its command goes first here when it does.
        Os::MacOs => &[(
            "Download and guide",
            "https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/macos.md",
        )],
        Os::Linux => &[
            (
                "Fedora (COPR)",
                "sudo dnf copr enable aclater/sacdfs && sudo dnf install --refresh sacdfs",
            ),
            (
                "Debian and Ubuntu (apt)",
                "sudo install -d -m 0755 /etc/apt/keyrings \
                 && sudo curl -fsSL -o /etc/apt/keyrings/sacdfs-archive-keyring.asc https://dsd-toolbox.github.io/sacdfs/sacdfs-archive-keyring.asc \
                 && sudo curl -fsSL -o /etc/apt/sources.list.d/sacdfs.sources https://dsd-toolbox.github.io/sacdfs/sacdfs.sources \
                 && sudo apt update && sudo apt install sacdfs",
            ),
            (
                "Other systems, and the newest packages",
                "https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/README.md",
            ),
        ],
    };
    steps
        .iter()
        .map(|(text, command)| InstallStep {
            text: (*text).into(),
            command: (*command).into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers_and_a_candidate_is_older() {
        let ready = |t: &str| parse(t).map(|v| v >= (Version(0, 12, 0), true));
        for (text, want) in [
            ("0.12.0", Some(true)),
            ("0.12.0+build.7", Some(true)),
            ("0.12.1-rc.1", Some(true)),
            ("1.0.0", Some(true)),
            ("0.12.0-rc.1", Some(false)),
            ("0.9.10", Some(false)),
            ("0.12", None),
            ("0.12.0.1", None),
            ("v0.12.0", None),
            ("", None),
        ] {
            assert_eq!(ready(text), want, "{text:?}");
        }
        assert_eq!(MIN_VERSION.to_string(), "0.12.0");
    }

    /// `testdata/sacdfs-help.json` is what a released sacdfs printed.
    #[test]
    fn the_known_options_are_those_of_sacdfs() {
        let printed = options_in(include_str!("../../../testdata/sacdfs-help.json")).unwrap();
        for known in known_options() {
            assert!(printed.contains(&known), "{known:?}");
        }
        let pauses = printed.iter().find(|o| o.name == "pauses").unwrap();
        assert_eq!(pauses.allowed, ["dropped", "kept"]);
    }

    #[test]
    fn a_document_of_another_layout_is_not_read() {
        for text in [
            "",
            "error: unexpected argument",
            "{}",
            r#"{"schema": 2, "options": [{"long": "format"}]}"#,
            r#"{"schema": 1, "options": []}"#,
            r#"{"schema": 1, "options": {}}"#,
        ] {
            assert_eq!(options_in(text), None, "{text}");
        }
    }

    #[test]
    fn the_user_guide_has_every_install_route() {
        let guide = include_str!("../../../docs/library.md");
        for step in [Os::Linux, Os::MacOs, Os::Windows].into_iter().flat_map(install_help) {
            for part in step.command.split(" && ") {
                assert!(guide.contains(part), "docs/library.md lacks `{part}`");
            }
        }
        assert!(guide.contains(&format!("sacdfs {MIN_VERSION} or later")));
    }
}
