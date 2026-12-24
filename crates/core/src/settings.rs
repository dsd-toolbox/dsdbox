//! Where dsdbox keeps its settings: `settings.toml` in the `dsdbox` folder of the user's configuration
//! folder (`~/.config/dsdbox/settings.toml` on Linux). Every shell and the command line use the same file.

use std::path::{Path, PathBuf};

/// `<config dir>/dsdbox/settings.toml`.
pub fn settings_path() -> PathBuf {
    settings_path_in(&dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")))
}

/// The settings file inside a configuration folder.
pub fn settings_path_in(config_dir: &Path) -> PathBuf {
    config_dir.join("dsdbox").join("settings.toml")
}

/// The name of the file with the converters the user added, beside `settings.toml`. It is a file of its own: the app
/// writes it and decides from it which programs may run, while `settings.toml` is the user's to edit.
pub const ADDED_CONVERTERS: &str = "added-converters.json";

pub fn added_converters_path() -> PathBuf {
    settings_path().with_file_name(ADDED_CONVERTERS)
}

/// The text of the settings file, or `None` when there is none (every setting then has its default).
pub fn read_settings(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Removes the settings file. True when there was one.
pub fn reset_settings(path: &Path) -> std::io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
