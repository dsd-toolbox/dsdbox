//! What a start of the app means: which file the command line (or a second start) names. No UI, no I/O.

/// The file a command line names, as an absolute path: the first argument after the program name that is not an
/// option (after `--` everything is a file). A relative path is taken from `cwd`, the folder of the start that sent
/// it: a second start may come from another folder than the running app. Some launchers pass a `file://` URI.
pub fn file_arg(args: &[String], cwd: &str) -> Option<String> {
    file_arg_on(args, cwd, cfg!(windows))
}

fn file_arg_on(args: &[String], cwd: &str, windows: bool) -> Option<String> {
    let mut only_files = false;
    for a in args.iter().skip(1) {
        if !only_files && a == "--" {
            only_files = true;
        } else if !a.is_empty() && (only_files || !a.starts_with('-')) {
            return match a.strip_prefix("file://") {
                Some(rest) => uri_path(rest, windows),
                None => Some(absolute(a, cwd, windows)),
            };
        }
    }
    None
}

fn absolute(path: &str, cwd: &str, windows: bool) -> String {
    let b = path.as_bytes();
    let is_absolute = if windows {
        // `C:\x`, `\\server\share` and `\x`; `C:x` is left as it is
        b.first().is_some_and(|c| matches!(c, b'\\' | b'/')) || b.get(1) == Some(&b':')
    } else {
        b.first() == Some(&b'/')
    };
    if is_absolute || cwd.is_empty() {
        return path.to_string();
    }
    let sep = if windows { '\\' } else { '/' };
    let ends_with_sep = cwd.ends_with(sep) || (windows && cwd.ends_with('/'));
    if ends_with_sep {
        format!("{cwd}{path}")
    } else {
        format!("{cwd}{sep}{path}")
    }
}

/// The path of a `file://` URI, given the part after `file://`. A URI that names another machine, or that does not
/// decode to text, is refused.
fn uri_path(rest: &str, windows: bool) -> Option<String> {
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    let path = percent_decode(path)?;
    // Windows reads two separators at the start, of either kind, as the name of another machine.
    let is_sep = |i: usize| matches!(path.as_bytes().get(i), Some(b'/' | b'\\'));
    if windows && is_sep(0) && is_sep(1) {
        return None;
    }
    let drive = path.as_bytes().get(2) == Some(&b':');
    Some(if windows && drive { path[1..].to_string() } else { path })
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |o: usize| b.get(i + o).and_then(|c| char::from(*c).to_digit(16));
        match (b[i], hex(1), hex(2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    if out.contains(&0) {
        return None;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix(args: &[&str]) -> Option<String> {
        file_arg_on(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), "/home/me", false)
    }
    fn win(args: &[&str]) -> Option<String> {
        file_arg_on(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), r"C:\Users\me", true)
    }

    #[test]
    fn a_plain_start_names_no_file() {
        assert_eq!(unix(&["app"]), None);
        assert_eq!(unix(&[]), None);
        assert_eq!(unix(&["app", "", "--flag", "--"]), None);
    }

    #[test]
    fn a_relative_path_belongs_to_the_folder_of_its_start() {
        assert_eq!(unix(&["app", "a disc.iso"]).unwrap(), "/home/me/a disc.iso");
        assert_eq!(unix(&["app", "/x/a.iso"]).unwrap(), "/x/a.iso");
        assert_eq!(win(&["app.exe", "a.iso"]).unwrap(), r"C:\Users\me\a.iso");
        assert_eq!(win(&["app.exe", r"D:\a.iso"]).unwrap(), r"D:\a.iso");
        assert_eq!(win(&["app.exe", r"\\nas\music\a.iso"]).unwrap(), r"\\nas\music\a.iso");
        assert_eq!(file_arg_on(&["app".into(), "a.iso".into()], "/", false).unwrap(), "/a.iso");
        assert_eq!(file_arg_on(&["app".into(), "a.iso".into()], "", false).unwrap(), "a.iso");
    }

    #[test]
    fn options_are_skipped_until_a_double_dash() {
        assert_eq!(unix(&["app", "-x", "/a.iso"]).unwrap(), "/a.iso");
        assert_eq!(unix(&["app", "--", "-x.iso"]).unwrap(), "/home/me/-x.iso");
    }

    #[test]
    fn a_file_uri_is_decoded() {
        assert_eq!(unix(&["app", "file:///m/Bj%C3%B6rk%20100%25.iso"]).unwrap(), "/m/Björk 100%.iso");
        assert_eq!(unix(&["app", "file://localhost/a.iso"]).unwrap(), "/a.iso");
        assert_eq!(unix(&["app", "file:///odd%2.iso"]).unwrap(), "/odd%2.iso");
        assert_eq!(win(&["app.exe", "file:///C:/a%20b.iso"]).unwrap(), "C:/a b.iso");
    }

    #[test]
    fn a_uri_that_is_no_local_text_path_is_refused() {
        assert_eq!(unix(&["app", "file://other/a.iso"]), None);
        assert_eq!(unix(&["app", "file:///a%00.iso"]), None);
        assert_eq!(unix(&["app", "file:///a%FF.iso"]), None);
        assert_eq!(unix(&["app", "file://"]), None);
        for uri in [
            "file:////server/share/a.iso",
            "file://localhost//server/share/a.iso",
            "file:///%2Fserver/share/a.iso",
            "file:///%5Cserver/share/a.iso",
            r"file:///\server\share\a.iso",
        ] {
            assert_eq!(win(&["app.exe", uri]), None, "{uri}");
        }
        // elsewhere that is a local path
        assert_eq!(unix(&["app", "file:////m/a.iso"]).unwrap(), "//m/a.iso");
    }
}
