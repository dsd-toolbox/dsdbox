//! The output folder keeps the folder of the app's earlier name, and the settings file lives in a `dsdbox` folder.

use dsdbox_core::output_dir_in;
use dsdbox_core::settings::{read_settings, reset_settings, settings_path_in};

#[test]
fn output_folder_is_dsdbox_by_default() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(output_dir_in(t.path()), t.path().join("dsdbox"));
}

#[test]
fn existing_legacy_folder_is_kept() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("DSD Toolbox")).unwrap();
    assert_eq!(output_dir_in(t.path()), t.path().join("DSD Toolbox"));
}

#[test]
fn new_folder_wins_when_both_exist() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("DSD Toolbox")).unwrap();
    std::fs::create_dir(t.path().join("dsdbox")).unwrap();
    assert_eq!(output_dir_in(t.path()), t.path().join("dsdbox"));
}

#[test]
fn settings_file_path_read_and_reset() {
    let t = tempfile::tempdir().unwrap();
    let p = settings_path_in(t.path());
    assert!(p.ends_with("dsdbox/settings.toml"));
    assert_eq!(read_settings(&p).unwrap(), None);
    assert!(!reset_settings(&p).unwrap());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "theme = \"dark\"\n").unwrap();
    assert_eq!(read_settings(&p).unwrap().as_deref(), Some("theme = \"dark\"\n"));
    assert!(reset_settings(&p).unwrap());
    assert_eq!(read_settings(&p).unwrap(), None);
}
