//! Error messages for people: what happened and what to do, with the technical text after it for a problem report.

/// The engine stopped on a bug of its own.
pub const PANICKED: &str = "internal error (engine panicked)";

/// The system errors a user can do something about, by their number on this system.
fn system_error(code: i32) -> Option<&'static str> {
    const GONE: &str = "A file or folder was not found. It may have been moved or renamed, or its drive is not connected.";
    const DENIED: &str = "The system does not let dsdbox read or write there. Check the permissions, or choose another folder.";
    const FULL: &str = "The disk is full. Free some space or choose another folder, then run it again.";
    const READ_ONLY: &str = "This disk or folder is read-only. Choose another folder.";
    const DRIVE: &str = "The drive reported an error. Check its connection and try again; if it happens again, the drive may be failing.";
    Some(match (cfg!(windows), code) {
        (false, 2) | (true, 2 | 3) => GONE,
        (false, 1 | 13) | (true, 5) => DENIED,
        (false, 28) | (true, 39 | 112) => FULL,
        (false, 30) | (true, 19) => READ_ONLY,
        (false, 5) | (true, 21 | 23 | 1117) => DRIVE,
        _ => return None,
    })
}

/// The number in `... (os error 13)`.
fn os_code(m: &str) -> Option<i32> {
    let (_, rest) = m.rsplit_once("(os error ")?;
    rest.split_once(')')?.0.parse().ok()
}

/// An engine's message in plain words. A message that is a sentence already stays as it is, but for a capital letter.
pub fn plain_error(m: &str) -> String {
    if m == PANICKED {
        return format!("Something went wrong inside dsdbox. The file may be damaged; the log file (About) says more. ({m})");
    }
    if let Some(words) = os_code(m).and_then(system_error) {
        return format!("{words} ({m})");
    }
    if let Some(why) = m.strip_prefix("invalid file: ") {
        return format!("The file is damaged, or it is not what its name says: {why}");
    }
    if let Some(why) = m.strip_prefix("unsupported: ") {
        return format!("dsdbox cannot work with this kind of file: {why}");
    }
    // not "dsdbox ..." or a file name: only a plain first word gets a capital
    let first = m.split(' ').next().unwrap_or_default();
    let plain = first != "dsdbox" && first.chars().all(|c| c.is_ascii_lowercase());
    match m.chars().next() {
        Some(c) if plain => format!("{}{}", c.to_ascii_uppercase(), &m[1..]),
        _ => m.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_error_says_what_to_do_and_keeps_its_text() {
        let (gone, denied) = if cfg!(windows) { (3, 5) } else { (2, 13) };
        for (code, words) in [(gone, "was not found"), (denied, "Check the permissions")] {
            let raw = format!("I/O error: {}", std::io::Error::from_raw_os_error(code));
            let m = plain_error(&raw);
            assert!(m.contains(words) && m.ends_with(&format!("({raw})")), "{m}");
        }
        assert_eq!(plain_error("odd (os error 9999)"), "Odd (os error 9999)");
    }

    #[test]
    fn library_words_are_turned_into_sentences() {
        assert_eq!(
            plain_error("invalid file: no fmt chunk"),
            "The file is damaged, or it is not what its name says: no fmt chunk"
        );
        assert!(plain_error("unsupported: DSD512").starts_with("dsdbox cannot work with this kind of file"));
        assert!(plain_error(PANICKED).starts_with("Something went wrong inside dsdbox."));
    }

    #[test]
    fn a_sentence_stays_as_it_is() {
        assert_eq!(plain_error("the file has no audio"), "The file has no audio");
        for m in [
            "",
            "Not enough free space in x",
            "ps3.local: no answer",
            "dsdbox-1",
            "é: bad",
            "dsdbox cannot",
        ] {
            assert_eq!(plain_error(m), m);
        }
    }
}
