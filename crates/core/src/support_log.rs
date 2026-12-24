//! The log file a user can attach to a problem report: starts, stops, job outcomes and internal errors.
//!
//! It stays on the user's machine, is readable by its owner only, and never grows past two files of [`MAX_BYTES`].
//! The home folder is written as `~`, so a report does not carry the user name in every path, and the address of a
//! PS3 is left out. File names can still appear, inside the error text of a failed job.

use crate::model::{Event, JobKind, Outcome};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE_NAME: &str = "dsdbox.log";
/// The file before the current one.
pub const OLD_NAME: &str = "dsdbox.old.log";
pub const MAX_BYTES: u64 = 512 * 1024;
/// One line is cut here, so a runaway message cannot push everything else out.
const MAX_LINE: usize = 4000;
/// Written in place of the name or address of a PS3.
const PS3_MASK: &str = "<PS3 address>";

pub struct SupportLog {
    path: PathBuf,
    /// The home folder in every way a message may spell it; see [`home_forms`].
    home: Vec<String>,
    max: u64,
    file: Mutex<(File, u64)>,
}

impl SupportLog {
    /// Opens (or creates) the log in `dir`. Only the first instance may call this: the file has one writer.
    pub fn open(dir: &Path) -> io::Result<SupportLog> {
        let home = dirs::home_dir().map(|h| h.display().to_string()).unwrap_or_default();
        SupportLog::open_with(dir, home, MAX_BYTES)
    }

    fn open_with(dir: &Path, home: String, max: u64) -> io::Result<SupportLog> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE_NAME);
        let file = open_private(&path)?;
        let old = dir.join(OLD_NAME);
        if old.exists() {
            make_private(&old);
        }
        let size = file.metadata()?.len();
        Ok(SupportLog {
            path,
            home: home_forms(&home),
            max,
            file: Mutex::new((file, size)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds one line. A log that cannot be written is never a reason to stop the app, so errors are dropped.
    pub fn line(&self, msg: &str) {
        let mut msg = msg.to_string();
        for home in &self.home {
            msg = replace_name(&msg, home, "~", false);
        }
        let mut text = format!("{} ", utc(SystemTime::now()));
        for c in msg.chars() {
            if text.len() >= MAX_LINE {
                text.push('…');
                break;
            }
            // one entry stays one line, and no control character reaches the terminal of whoever reads it
            text.push(if c.is_control() { ' ' } else { c });
        }
        text.push('\n');

        let mut f = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if f.1 > 0 && f.1 + text.len() as u64 > self.max {
            // After a failed rename the file is still the current one: it is written on, and tried again next time.
            if std::fs::rename(&self.path, self.path.with_file_name(OLD_NAME)).is_ok() {
                if let Ok(new) = open_private(&self.path) {
                    *f = (new, 0);
                }
            }
        }
        if f.0.write_all(text.as_bytes()).is_ok() {
            f.1 += text.len() as u64;
        }
    }

    /// Logs what a support case needs from an engine event: how a job ended. Progress is not logged.
    pub fn event(&self, e: &Event) {
        let Event::Result(r) = e else { return };
        let how = match &r.outcome {
            Outcome::Done => "done".to_string(),
            Outcome::Cancelled => "cancelled".to_string(),
            Outcome::Failed(m) => {
                // the input of such a job is `host:port`, and most network errors repeat it
                let host = match r.kind {
                    JobKind::DiscPs3 => r.input.rsplit_once(':').map_or("", |(host, _)| host),
                    _ => "",
                };
                format!("failed: {}", replace_name(m, host, PS3_MASK, true))
            }
        };
        self.line(&format!(
            "job {} {} [{}] {} ms: {how}",
            r.id,
            r.kind.label(),
            r.preset,
            r.duration_ms
        ));
    }
}

/// Writes every panic of the process to the log, then calls the hook that was there before.
pub fn log_panics(log: Arc<SupportLog>) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log.line(&format!("internal error in thread {}: {info}", thread.name().unwrap_or("?")));
        before(info);
    }));
}

/// The spellings of the home folder to look for: as it is and, for a Windows path, with the doubled backslashes of
/// Rust's debug form and with forward slashes. None for a home of `/`, which would turn every path into `~`.
fn home_forms(home: &str) -> Vec<String> {
    let home = home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return Vec::new();
    }
    let mut forms = vec![home.to_string()];
    if home.contains('\\') {
        forms.push(home.replace('\\', "\\\\"));
        forms.push(home.replace('\\', "/"));
    }
    forms
}

/// Replaces `name` in `text` where the name ends there: `/home/user` is not replaced in `/home/username`. With
/// `whole_word` it must start there too.
fn replace_name(text: &str, name: &str, with: &str, whole_word: bool) -> String {
    if name.is_empty() {
        return text.to_string();
    }
    let in_word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let goes_on = |rest: &str| {
        let mut c = rest.chars();
        match c.next() {
            // `al.b` and `al@b` are other names, a full stop after `al` is not
            Some('.' | '@') => c.next().is_some_and(in_word),
            Some(c) => in_word(c),
            None => false,
        }
    };
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in text.match_indices(name) {
        let end = at + name.len();
        let starts_inside = whole_word && text[..at].ends_with(in_word);
        if !starts_inside && !goes_on(&text[end..]) {
            out.push_str(&text[done..at]);
            out.push_str(with);
            done = end;
        }
    }
    out.push_str(&text[done..]);
    out
}

fn open_private(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let file = o.open(path)?;
    // the mode above counts only for a new file
    make_private(path);
    Ok(file)
}

/// Takes the rights of everyone but the owner away. A file system without such rights is no reason to have no log, so
/// an error is dropped.
fn make_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// `2026-12-23T16:30:00Z`
pub fn utc(t: SystemTime) -> String {
    let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, s) = (s / 86_400, s % 86_400);
    // civil date from days since 1970-01-01, with years that start in March
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn read(dir: &Path, name: &str) -> String {
        std::fs::read_to_string(dir.join(name)).unwrap()
    }

    #[test]
    fn dates_are_right() {
        for (s, want) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_735_689_599, "2024-12-31T23:59:59Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(UNIX_EPOCH + Duration::from_secs(s)), want);
        }
    }

    #[test]
    fn an_entry_is_one_line_without_the_home_folder() {
        let d = tempfile::tempdir().unwrap();
        let log = SupportLog::open_with(d.path(), "/home/user".into(), MAX_BYTES).unwrap();
        log.line("cannot read /home/user/a.dsf\nsecond\x1b[31m");
        let t = read(d.path(), FILE_NAME);
        assert!(t.ends_with(" cannot read ~/a.dsf second [31m\n"), "{t}");
        assert_eq!(t.lines().count(), 1);
    }

    #[test]
    fn only_the_home_folder_itself_is_replaced() {
        let d = tempfile::tempdir().unwrap();
        for (home, msg, want) in [
            ("/srv/al", "/srv/al/x and /srv/alice/x", "~/x and /srv/alice/x"),
            ("/srv/al", "/srv/al.b/x /srv/al-b /srv/al@b", "/srv/al.b/x /srv/al-b /srv/al@b"),
            ("/srv/al", "no /srv/al: \"/srv/al\" in /srv/al.", "no ~: \"~\" in ~."),
            ("/srv/al/", "/srv/al/x /srv/al", "~/x ~"),
            ("/", "/a/b", "/a/b"),
            (r"C:\Users\user", r"C:\Users\user\x C:\Users\username\x", r"~\x C:\Users\username\x"),
            (
                r"C:\Users\user",
                r#""C:\\Users\\user\\x" "C:\\Users\\username""#,
                r#""~\\x" "C:\\Users\\username""#,
            ),
            (r"C:\Users\user", "C:/Users/user/x", "~/x"),
        ] {
            let log = SupportLog::open_with(d.path(), home.into(), MAX_BYTES).unwrap();
            log.line(msg);
            let t = read(d.path(), FILE_NAME);
            assert_eq!(t.lines().last().unwrap().split_once(' ').unwrap().1, want, "home {home}");
        }
    }

    #[test]
    fn a_failed_ps3_job_does_not_name_the_console() {
        let d = tempfile::tempdir().unwrap();
        let log = SupportLog::open_with(d.path(), String::new(), MAX_BYTES).unwrap();
        for (kind, input, error, want) in [
            (
                JobKind::DiscPs3,
                "192.0.2.7:2002",
                "to 192.0.2.7:2002: refused",
                "to <PS3 address>:2002: refused",
            ),
            (
                JobKind::DiscPs3,
                "2001:db8::7:2002",
                "2001:db8::7:2002: lost",
                "<PS3 address>:2002: lost",
            ),
            (
                JobKind::DiscPs3,
                "ps3.lan:2002",
                "no ps3.lan, my-ps3.lan",
                "no <PS3 address>, my-ps3.lan",
            ),
            (JobKind::DiscIso, "/m/a.iso", "/m/a.iso: cut short", "/m/a.iso: cut short"),
        ] {
            log.event(&Event::Result(crate::model::JobResult {
                id: 1,
                kind,
                name: input.into(),
                input: input.into(),
                preset: "DSF".into(),
                output: String::new(),
                outputs: Vec::new(),
                out_dir: String::new(),
                duration_ms: 5,
                outcome: Outcome::Failed(error.into()),
                detail: String::new(),
                data: None,
            }));
            let t = read(d.path(), FILE_NAME);
            assert!(t.ends_with(&format!(" [DSF] 5 ms: failed: {want}\n")), "{t}");
        }
    }

    #[test]
    fn a_restart_continues_the_file_and_the_size_is_bounded() {
        let d = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            let log = SupportLog::open_with(d.path(), String::new(), 1000).unwrap();
            log.line("start");
        }
        assert_eq!(read(d.path(), FILE_NAME).lines().count(), 2);
        let log = SupportLog::open_with(d.path(), String::new(), 1000).unwrap();
        for i in 0..200 {
            log.line(&format!("entry {i}"));
        }
        let (new, old) = (read(d.path(), FILE_NAME), read(d.path(), OLD_NAME));
        assert!(new.len() <= 1000 && old.len() <= 1000, "{} {}", new.len(), old.len());
        assert!(new.ends_with("entry 199\n"));
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_long_message_is_cut() {
        let d = tempfile::tempdir().unwrap();
        let log = SupportLog::open_with(d.path(), String::new(), MAX_BYTES).unwrap();
        log.line(&"ö".repeat(100_000));
        assert!(read(d.path(), FILE_NAME).len() < MAX_LINE + 10);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let log = SupportLog::open(d.path()).unwrap();
        assert_eq!(std::fs::metadata(log.path()).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn a_log_with_wider_rights_loses_them() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let files = [d.path().join(FILE_NAME), d.path().join(OLD_NAME)];
        for f in &files {
            std::fs::write(f, "before\n").unwrap();
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        SupportLog::open(d.path()).unwrap();
        for f in &files {
            assert_eq!(std::fs::metadata(f).unwrap().permissions().mode() & 0o777, 0o600, "{f:?}");
            assert_eq!(std::fs::read_to_string(f).unwrap(), "before\n");
        }
    }
}
