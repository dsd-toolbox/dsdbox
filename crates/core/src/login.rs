//! Mounts at login: the entry that makes the system start sacdfs when the user logs in. The entry is the setting itself;
//! nothing else remembers it, and nothing is left of it when it is switched off.
//!
//! - Linux: `dsdbox-library.desktop` in the user's autostart folder (XDG), which every desktop reads.
//! - macOS: a launch agent, `io.github.dsd_toolbox.dsdbox.library.plist`.
//! - Windows: the value `dsdbox Library` in the user's Run key. It starts the desktop app with [`ARGUMENT`], which starts
//!   sacdfs without a console window and ends. What to start is in `mount-at-login.json`: a Run value has room for 260
//!   characters only.

use crate::converters::Os;
use crate::mount::{MountSpec, LINUX_ARGUMENTS};
use crate::settings::write_private;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

/// Makes the desktop app only start sacdfs, as the entry says, and end (Windows).
pub const ARGUMENT: &str = "--mount-at-login";

const AGENT: &str = "io.github.dsd_toolbox.dsdbox.library";
/// The key of the user's programs that Windows starts at login.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Where the entry of one user is, whether or not it exists.
pub struct LoginEntry {
    file: PathBuf,
    /// Windows only.
    run_key: String,
}

impl LoginEntry {
    /// The entry of the user who runs this program; `None` when the system does not say where their files are.
    pub fn of_user() -> Option<LoginEntry> {
        let folder = match Os::current() {
            Os::Linux => dirs::config_dir()?.join("autostart"),
            Os::MacOs => dirs::home_dir()?.join("Library").join("LaunchAgents"),
            Os::Windows => dirs::config_dir()?.join("dsdbox"),
        };
        Some(LoginEntry::in_folder(&folder, RUN_KEY))
    }

    /// An entry in another folder and, on Windows, another key below `HKEY_CURRENT_USER`.
    pub fn in_folder(folder: &Path, run_key: &str) -> LoginEntry {
        let name = match Os::current() {
            Os::Linux => "dsdbox-library.desktop".into(),
            Os::MacOs => format!("{AGENT}.plist"),
            Os::Windows => "mount-at-login.json".into(),
        };
        LoginEntry {
            file: folder.join(name),
            run_key: run_key.into(),
        }
    }

    /// What is mounted at login; `None` when nothing is. An entry that somebody else has rewritten comes without arguments.
    pub fn read(&self) -> Result<Option<MountSpec>> {
        if cfg!(windows) && !run_value::exists(&self.run_key)? {
            return Ok(None);
        }
        let text = match std::fs::read(&self.file) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == ErrorKind::NotFound && !cfg!(windows) => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        if cfg!(target_os = "linux") && is_disabled(&text) {
            return Ok(None);
        }
        let spec = match Os::current() {
            Os::Linux => spec_in_desktop_entry(&text),
            Os::MacOs => spec_in_launch_agent(&text),
            Os::Windows => serde_json::from_str(&text).ok(),
        };
        Ok(Some(spec.unwrap_or(MountSpec {
            program: String::new(),
            arguments: Vec::new(),
        })))
    }

    /// Mounts this at each login from the next one on, instead of what was set before.
    pub fn write(&self, spec: &MountSpec) -> Result<()> {
        if spec.arguments.iter().chain([&spec.program]).any(|a| a.contains(char::is_control)) {
            let what = "a path with a line break or another control character cannot be used at login";
            return Err(Error::new(ErrorKind::InvalidInput, what));
        }
        let text = match Os::current() {
            Os::Linux => desktop_entry(spec),
            Os::MacOs => launch_agent(spec),
            Os::Windows => serde_json::to_string_pretty(spec)?,
        };
        write_private(&self.file, text.as_bytes())?;
        if cfg!(windows) {
            let app = std::env::current_exe()?;
            let set = run_value::set(&self.run_key, &format!("\"{}\" {ARGUMENT}", app.display()));
            if set.is_err() {
                let _ = std::fs::remove_file(&self.file); // of no use alone
            }
            set?;
        }
        Ok(())
    }

    /// Mounts nothing at login any more. A sacdfs that runs goes on.
    pub fn remove(&self) -> Result<()> {
        if cfg!(windows) {
            run_value::remove(&self.run_key)?;
        }
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// What the desktop app does when it was started with [`ARGUMENT`]: starts sacdfs and leaves it running.
    pub fn start(&self) -> Result<()> {
        match self.read()? {
            Some(spec) if !spec.program.is_empty() => {
                let mut sacdfs = crate::mount::command(&spec);
                sacdfs.stderr(std::process::Stdio::null()).spawn().map(drop)
            }
            _ => Ok(()),
        }
    }
}

/// See the Desktop Entry Specification, "The Exec key": every argument is quoted, a percent sign is doubled, and the
/// escapes of the quotes are escaped once more, as in every value of the file.
fn desktop_entry(spec: &MountSpec) -> String {
    let own = LINUX_ARGUMENTS.map(String::from);
    let words = [&spec.program].into_iter().chain(&own).chain(&spec.arguments);
    let quoted = words.map(|w| {
        let mut q = String::from("\"");
        for c in w.chars() {
            match c {
                '"' | '`' | '$' | '\\' => q.extend(['\\', c]),
                '%' => q.push_str("%%"),
                _ => q.push(c),
            }
        }
        (q + "\"").replace('\\', r"\\")
    });
    let exec = quoted.collect::<Vec<_>>().join(" ");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=dsdbox Library\n\
         Comment=Mounts your disc images with sacdfs. Made by dsdbox: switch it off on its Library page.\n\
         Exec={exec}\n\
         Terminal=false\n"
    )
}

/// The settings of a desktop can switch an entry off without removing it.
fn is_disabled(entry: &str) -> bool {
    entry
        .lines()
        .any(|l| matches!(l.trim_end(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
}

fn spec_in_desktop_entry(entry: &str) -> Option<MountSpec> {
    let exec = entry.lines().find_map(|l| l.strip_prefix("Exec="))?.replace(r"\\", r"\");
    let mut words = Vec::new();
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => continue,
            '"' => {}
            _ => return None, // not written by dsdbox
        }
        let mut word = String::new();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' | '%' => word.push(chars.next()?),
                c => word.push(c),
            }
        }
        words.push(word);
    }
    let own = |w: &String| LINUX_ARGUMENTS.contains(&w.as_str());
    spec_of(words.into_iter().filter(|w| !own(w)))
}

fn spec_of(mut words: impl Iterator<Item = String>) -> Option<MountSpec> {
    Some(MountSpec {
        program: words.next()?,
        arguments: words.collect(),
    })
}

const XML: [(&str, &str); 3] = [("&", "&amp;"), ("<", "&lt;"), (">", "&gt;")];

/// See launchd.plist(5).
fn launch_agent(spec: &MountSpec) -> String {
    let words = [&spec.program].into_iter().chain(&spec.arguments);
    let words: String = words
        .map(|w| XML.iter().fold(w.clone(), |w, (c, code)| w.replace(c, code)))
        .map(|w| format!("\t\t<string>{w}</string>\n"))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Mounts your disc images with sacdfs. Made by dsdbox: switch it off on its Library page. -->
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{AGENT}</string>
	<key>ProgramArguments</key>
	<array>
{words}	</array>
	<key>RunAtLoad</key>
	<true/>
</dict>
</plist>
"#
    )
}

fn spec_in_launch_agent(plist: &str) -> Option<MountSpec> {
    let words = plist.split_once("<array>")?.1.split_once("</array>")?.0;
    let words = words.split("<string>").skip(1).filter_map(|w| Some(w.split_once("</string>")?.0));
    spec_of(words.map(|w| XML.iter().rev().fold(w.to_owned(), |w, (c, code)| w.replace(code, c))))
}

/// The value in the user's Run key.
#[cfg(windows)]
#[allow(unsafe_code)]
mod run_value {
    use std::ffi::c_void;
    use std::io::{Error, Result};
    use std::ptr::null_mut;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(key: isize, below: *const u16, name: *const u16, kind: u32, data: *const c_void, bytes: u32) -> i32;
        fn RegGetValueW(
            key: isize,
            below: *const u16,
            name: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            bytes: *mut u32,
        ) -> i32;
        fn RegDeleteKeyValueW(key: isize, below: *const u16, name: *const u16) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const REG_SZ: u32 = 1;
    const RRF_RT_ANY: u32 = 0xffff;
    const ERROR_FILE_NOT_FOUND: i32 = 2;

    const NAME: &str = "dsdbox Library";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Whether there was something; the value may be missing, or the whole key.
    fn found(code: i32) -> Result<bool> {
        match code {
            0 => Ok(true),
            ERROR_FILE_NOT_FOUND => Ok(false),
            _ => Err(Error::from_raw_os_error(code)),
        }
    }

    pub fn exists(key: &str) -> Result<bool> {
        let (key, name) = (wide(key), wide(NAME));
        // SAFETY: the signature is that of winreg.h; both texts end with a zero and live until the call returns, and the
        // other pointers may be null when only the existence is asked for.
        found(unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_ANY,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        })
    }

    pub fn set(key: &str, text: &str) -> Result<()> {
        let (key, name, text) = (wide(key), wide(NAME), wide(text));
        let bytes = u32::try_from(text.len() * 2).map_err(Error::other)?;
        // SAFETY: as above; `bytes` is the size of `text` with its zero.
        match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, text.as_ptr().cast(), bytes) } {
            0 => Ok(()),
            code => Err(Error::from_raw_os_error(code)),
        }
    }

    pub fn remove(key: &str) -> Result<()> {
        let (key, name) = (wide(key), wide(NAME));
        // SAFETY: as above.
        found(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }).map(drop)
    }
}

/// Never called: the other systems have no registry.
#[cfg(not(windows))]
mod run_value {
    use std::io::Result;

    pub fn exists(_: &str) -> Result<bool> {
        Ok(false)
    }
    pub fn set(_: &str, _: &str) -> Result<()> {
        Ok(())
    }
    pub fn remove(_: &str) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(arguments: &[&str]) -> MountSpec {
        MountSpec {
            program: "/opt/my tools/sacdfs".into(),
            arguments: arguments.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn a_desktop_entry_quotes_what_its_specification_says() {
        let s = spec(&["--format=dsf", r#"/iso/50% "live" $1 `x` a\b"#, "/tracks"]);
        let text = desktop_entry(&s);
        let exec = text.lines().find(|l| l.starts_with("Exec=")).unwrap();
        assert_eq!(
            exec,
            r#"Exec="/opt/my tools/sacdfs" "--foreground" "--verbose" "--format=dsf" "/iso/50%% \\"live\\" \\$1 \\`x\\` a\\\\b" "/tracks""#
        );
        assert_eq!(spec_in_desktop_entry(&text), Some(s));
        for other in ["", "Exec=", "Exec=sacdfs /iso /tracks", "Exec=\"sacdfs"] {
            assert_eq!(spec_in_desktop_entry(other), None, "{other}");
        }
    }

    #[test]
    fn an_entry_that_the_desktop_switched_off_is_off() {
        let text = desktop_entry(&spec(&["/iso", "/tracks"]));
        assert!(!is_disabled(&text));
        for line in ["Hidden=true", "X-GNOME-Autostart-enabled=false"] {
            assert!(is_disabled(&format!("{text}{line}\n")), "{line}");
        }
    }

    #[test]
    fn a_launch_agent_escapes_its_text() {
        let s = spec(&["/iso/<A> & B &lt;", "/tracks"]);
        let text = launch_agent(&s);
        assert!(text.contains("<string>/iso/&lt;A&gt; &amp; B &amp;lt;</string>"), "{text}");
        assert_eq!(spec_in_launch_agent(&text), Some(s));
        assert_eq!(spec_in_launch_agent("<plist/>"), None);
    }
}
