//! The `dsdbox` command line, run as a process: subcommands, the settings folder, the disc commands.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn dsdbox(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dsdbox"));
    c.args(args);
    c
}

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

fn testdata(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(name)
}

fn run(c: &mut Command) -> Output {
    c.output().expect("run dsdbox")
}

#[test]
fn help_lists_the_subcommands() {
    let o = run(&mut dsdbox(&["--help"]));
    assert!(o.status.success());
    let t = text(&o.stdout);
    for s in [
        "copy",
        "upsample",
        "convert",
        "measure",
        "converters",
        "info",
        "isrc-submit",
        "settings",
    ] {
        assert!(t.contains(s), "--help lacks {s}: {t}");
    }
    assert!(!t.contains("ps3sim"), "the developer command is hidden");
}

#[test]
fn version_names_the_command() {
    let o = run(&mut dsdbox(&["--version"]));
    assert!(text(&o.stdout).starts_with("dsdbox "));
}

#[test]
fn settings_path_is_in_the_dsdbox_folder() {
    let t = tempfile::tempdir().unwrap();
    let o = run(dsdbox(&["settings", "path"]).env("XDG_CONFIG_HOME", t.path()));
    assert!(o.status.success());
    assert_eq!(text(&o.stdout).trim(), t.path().join("dsdbox/settings.toml").display().to_string());
}

#[test]
fn settings_show_and_reset() {
    let t = tempfile::tempdir().unwrap();
    let show = |t: &Path| run(dsdbox(&["settings", "show"]).env("XDG_CONFIG_HOME", t));
    assert!(text(&show(t.path()).stdout).contains("no settings file"));
    std::fs::create_dir_all(t.path().join("dsdbox")).unwrap();
    std::fs::write(t.path().join("dsdbox/settings.toml"), "x = 1\n").unwrap();
    assert_eq!(text(&show(t.path()).stdout), "x = 1\n");
    let o = run(dsdbox(&["settings", "reset"]).env("XDG_CONFIG_HOME", t.path()));
    assert!(o.status.success());
    assert!(!t.path().join("dsdbox/settings.toml").exists());
    assert!(text(&show(t.path()).stdout).contains("no settings file"));
}

#[test]
fn info_prints_the_disc_and_json() {
    let iso = testdata("full-text.iso");
    let o = run(&mut dsdbox(&["info", iso.to_str().unwrap()]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("Area"), "{}", text(&o.stdout));
    let o = run(&mut dsdbox(&["info", "--json", iso.to_str().unwrap()]));
    assert!(o.status.success());
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("JSON");
    assert!(v.get("disc").is_some());
}

#[test]
fn info_of_a_missing_image_fails() {
    let o = run(&mut dsdbox(&["info", "/nonexistent/disc.iso"]));
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn copy_dry_run_plans_files_without_writing() {
    let iso = testdata("full-text.iso");
    let out = tempfile::tempdir().unwrap();
    let o = run(&mut dsdbox(&[
        "copy",
        "--dry-run",
        "--no-musicbrainz",
        "-o",
        out.path().to_str().unwrap(),
        iso.to_str().unwrap(),
    ]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains(".dsf"), "{}", text(&o.stdout));
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn copy_accepts_multi_as_the_multichannel_area() {
    let o = run(&mut dsdbox(&["copy", "--area", "nonsense", "x.iso"]));
    assert_eq!(o.status.code(), Some(2));
    assert!(text(&o.stderr).contains("--area is stereo, multichannel (multi) or both"));
}

#[test]
fn convert_writes_one_flac() {
    let out = tempfile::tempdir().unwrap();
    let src = testdata("test-stereo-dsd64-1khz.dsf");
    let o = run(&mut dsdbox(&[
        "convert",
        "--to",
        "flac",
        "--bits",
        "24",
        "-o",
        out.path().to_str().unwrap(),
        src.to_str().unwrap(),
    ]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let files: Vec<_> = std::fs::read_dir(out.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].to_string_lossy().ends_with(".flac"));
}

#[test]
fn convert_writes_one_ogg_flac() {
    let out = tempfile::tempdir().unwrap();
    let src = testdata("test-stereo-dsd64-1khz.dsf");
    let o = run(&mut dsdbox(&[
        "convert",
        "--to",
        "oga",
        "-o",
        out.path().to_str().unwrap(),
        src.to_str().unwrap(),
    ]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let files: Vec<_> = std::fs::read_dir(out.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].to_string_lossy().ends_with(".oga"));
}

#[test]
fn convert_rejects_alac_at_24_bits() {
    let o = run(&mut dsdbox(&["convert", "--to", "alac", "--bits", "24", "x.dsf"]));
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn upsample_rejects_an_unknown_rate() {
    let o = run(&mut dsdbox(&["upsample", "--rate", "100", "x.dsf"]));
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn measure_prints_json_results() {
    let out = tempfile::tempdir().unwrap();
    let src = testdata("test-stereo-dsd64-1khz.dsf");
    let o = run(&mut dsdbox(&[
        "measure",
        "--json",
        "-o",
        out.path().to_str().unwrap(),
        src.to_str().unwrap(),
    ]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let first = text(&o.stdout).lines().next().unwrap().to_string();
    let v: serde_json::Value = serde_json::from_str(&first).expect("JSON");
    assert_eq!(v["outcome"], "done");
}

#[test]
fn isrc_submit_has_its_help() {
    let o = run(&mut dsdbox(&["isrc-submit", "--help"]));
    assert!(o.status.success(), "{}", text(&o.stderr));
    let t = text(&o.stdout);
    for s in ["--user", "--dry-run", "--mb-release", "--mb-text-search"] {
        assert!(t.contains(s), "isrc-submit --help lacks {s}: {t}");
    }
    assert!(!t.contains("mb-replay"), "the developer option is hidden");
}

/// A file name can hold terminal escape sequences; they are shown, not sent.
#[test]
fn file_names_are_escaped_on_the_terminal() {
    let name = "a\u{1b}]0;x\u{7}.dsf";
    for cmd in ["convert", "upsample", "measure", "info"] {
        let dir = tempfile::tempdir().unwrap();
        let mut c = dsdbox(&[cmd, name]);
        let o = run(c.current_dir(dir.path()).env("HOME", dir.path()));
        assert_eq!(o.status.code(), Some(1), "{cmd}: {}", text(&o.stderr));
        for out in [&o.stdout, &o.stderr] {
            assert!(!out.contains(&0x1b) && !out.contains(&7), "{cmd}: {:?}", text(out));
        }
        assert!(text(&o.stderr).contains("a\\x1b]0;x\\x07.dsf"), "{cmd}: {}", text(&o.stderr));
    }
}

#[test]
fn converters_are_listed_as_text_and_json() {
    let empty = tempfile::tempdir().unwrap();
    let list = |args: &[&str]| run(dsdbox(args).env("PATH", empty.path()).env("HOME", empty.path()));
    let o = list(&["converters"]);
    assert!(o.status.success());
    let t = text(&o.stdout);
    for name in ["FFmpeg", "SoX", "SoX_ng", "dsd2pcm"] {
        assert!(t.contains(name), "{t}");
    }
    let o = list(&["converters", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["converters"].as_array().unwrap().len(), 4);
    assert!(!v["help"].as_array().unwrap().is_empty());
    #[cfg(target_os = "linux")] // no other place than PATH is searched there
    assert!(t.contains("Not found") && v["converters"][0]["installed"] == false, "{t}");
}

/// The stereo and the multichannel folder of one disc have the same file names.
#[test]
fn convert_writes_every_input_of_a_run() {
    let t = tempfile::tempdir().unwrap();
    let mut args: Vec<String> = ["convert", "--to", "wav", "--pcm-rate", "88200", "-o"].map(String::from).into();
    let out = t.path().join("out");
    args.push(out.display().to_string());
    for album in ["Album [SACD]", "Album [SACD 5.1]"] {
        std::fs::create_dir(t.path().join(album)).unwrap();
        for name in ["01 - First.dsf", "02 - Second.dsf", "03 - Third.dsf"] {
            let input = t.path().join(album).join(name);
            std::fs::copy(testdata("test-stereo-dsd64-1khz.dsf"), &input).unwrap();
            args.push(input.display().to_string());
        }
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let o = run(&mut dsdbox(&args));
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("1 skipped"), "{}", text(&o.stderr));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 6);
}

/// A usage error of the terminal app: exit status 2 and one line on standard error, no panic.
fn usage_error(c: &mut Command) -> String {
    let o = run(c.stdin(Stdio::null()).stdout(Stdio::null()));
    let e = text(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{e}");
    assert_eq!(e.lines().count(), 1, "{e}");
    e
}

#[test]
fn an_unknown_command_is_a_usage_error_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("disc.iso"), b"").unwrap();
    for args in [&["extract", "disc.iso"][..], &["mb-login"], &["disc.iso", "gone.dsf"]] {
        let e = usage_error(dsdbox(args).current_dir(dir.path()));
        let bad = args.iter().find(|a| **a != "disc.iso").unwrap();
        assert!(e.contains(&format!("'{bad}' is neither a command nor an existing file")), "{e}");
    }
    let e = usage_error(dsdbox(&["a\u{1b}]0;x\u{7}"]).current_dir(dir.path()));
    assert!(e.contains("a\\x1b]0;x\\x07"), "{e}");
}

#[test]
fn the_terminal_app_without_a_terminal_says_so() {
    let iso = testdata("full-text.iso");
    for args in [vec![], vec![iso.to_str().unwrap()]] {
        let e = usage_error(&mut dsdbox(&args));
        assert!(e.contains("needs a terminal on standard output"), "{e}");
    }
}

/// The same with the descriptors closed, not only sent to the null device.
#[cfg(unix)]
#[test]
fn closed_standard_streams_do_not_panic() {
    for (args, want) in [("", "needs a terminal"), ("mb-login", "'mb-login' is neither")] {
        let script = format!("exec \"$0\" {args} <&- >&-");
        let e = usage_error(Command::new("sh").args(["-c", &script, env!("CARGO_BIN_EXE_dsdbox")]));
        assert!(e.contains(want), "{e}");
    }
}
