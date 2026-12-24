//! Where sacdfs is looked for, on made-up computers. Paths are joined with the separator of the system the test runs on.

use dsdbox_core::converters::{Machine, Os};
use dsdbox_core::sacdfs::{installed, search};
use dsdbox_core::SacdfsState;
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Fake {
    os: Os,
    env: Vec<(&'static str, &'static str)>,
    path: Vec<&'static str>,
    programs: Vec<PathBuf>,
    sandboxed: bool,
}

fn at(parts: &[&str]) -> PathBuf {
    parts.iter().collect()
}

fn fake(os: Os, programs: &[&[&str]]) -> Fake {
    Fake {
        os,
        env: vec![],
        path: vec![],
        programs: programs.iter().map(|p| at(p)).collect(),
        sandboxed: false,
    }
}

impl Machine for Fake {
    fn os(&self) -> Os {
        self.os
    }
    fn env_dir(&self, name: &str) -> Option<PathBuf> {
        self.env.iter().find(|(n, _)| *n == name).map(|(_, d)| d.into())
    }
    fn path_dirs(&self) -> Vec<PathBuf> {
        self.path.iter().map(PathBuf::from).collect()
    }
    fn is_program(&self, path: &Path) -> bool {
        self.programs.iter().any(|p| p == path)
    }
    fn subfolders(&self, dir: &Path) -> Vec<PathBuf> {
        let below = |p: &PathBuf| p.strip_prefix(dir).ok()?.components().next().map(|c| dir.join(c));
        self.programs.iter().filter_map(below).collect()
    }
    fn sandboxed(&self) -> bool {
        self.sandboxed
    }
}

#[test]
fn linux_looks_in_path_then_where_the_installers_put_it() {
    let (own, system) = (["/home/me", ".local", "bin", "sacdfs"], ["/usr/bin", "sacdfs"]);
    let mut m = fake(Os::Linux, &[&own, &system, &["/opt/x", "sacdfs"]]);
    m.env = vec![("HOME", "/home/me")];
    assert_eq!(installed(&m), [at(&system), at(&own)]);
    m.path = vec!["/opt/x", "/usr/bin"];
    assert_eq!(installed(&m), [at(&["/opt/x", "sacdfs"]), at(&system), at(&own)], "each once");
}

#[test]
fn mac_takes_the_nfs_program_and_the_newest_unpacked_release() {
    let release = |v| ["/Users/me", "sacdfs", v, "sacdfs-nfs"];
    let (old, new) = (release("sacdfs-0.9.1-aarch64-macos"), release("sacdfs-0.12.3-aarch64-macos"));
    let brew = ["/opt/homebrew/bin", "sacdfs-nfs"];
    let mut m = fake(Os::MacOs, &[&old, &new, &release("notes"), &["/opt/homebrew/bin", "sacdfs"]]);
    m.env = vec![("HOME", "/Users/me")];
    assert_eq!(installed(&m), [at(&new), at(&old)]);
    m.programs.push(at(&brew));
    assert_eq!(installed(&m)[0], at(&brew));
}

#[test]
fn windows_finds_the_setup_program_and_the_zip_without_path() {
    let setup = ["P:", "sacdfs", "sacdfs-win.exe"];
    let zip = ["L:", "Programs", "sacdfs", "sacdfs-win.exe"];
    let service = ["P:", "sacdfs-win.exe"];
    let mut m = fake(Os::Windows, &[&service, &zip, &setup, &["D:", "sacdfs-win.cmd"]]);
    m.path = vec!["D:"];
    assert_eq!(installed(&m), Vec::<PathBuf>::new(), "a batch file does not count");
    m.env = vec![("ProgramFiles", "P:"), ("LOCALAPPDATA", "L:")];
    assert_eq!(installed(&m), [at(&setup), at(&zip), at(&service)]);
}

#[test]
fn a_sandbox_is_told_apart_from_a_missing_program() {
    let mut m = fake(Os::Linux, &[]);
    let look = |m: &Fake| search(m, Duration::from_secs(1));
    assert_eq!(look(&m).state, SacdfsState::Missing);
    assert!(!look(&m).install.is_empty());
    m.sandboxed = true;
    assert_eq!(look(&m).state, SacdfsState::Sandboxed);
    assert!(look(&m).install.is_empty());
}
