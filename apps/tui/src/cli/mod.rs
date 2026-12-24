//! The scriptable side of `dsdbox`: the subcommands, on the same engine and the same settings as the terminal app.

pub mod args;
mod converters;
mod disc;
mod jobs;
mod prompt;

use args::{Cmd, SettingsAction};

/// Runs a subcommand and returns the process exit code.
pub fn run(cmd: Cmd) -> i32 {
    match cmd {
        Cmd::Copy(a) => disc::copy_discs(a),
        Cmd::Info(a) => disc::info(a),
        Cmd::Ps3sim(a) => disc::ps3sim(a),
        Cmd::Upsample(a) => jobs::upsample(a),
        Cmd::Convert(a) => jobs::convert(a),
        Cmd::Measure(a) => jobs::measure(a),
        Cmd::Converters(a) => converters::list(&a),
        Cmd::IsrcSubmit(a) => disc::isrc_submit(&a),
        Cmd::Settings(a) => settings(a.action),
    }
}

fn settings(action: SettingsAction) -> i32 {
    use dsdbox_core::settings::{read_settings, reset_settings, settings_path};
    let path = settings_path();
    match action {
        SettingsAction::Path => {
            println!("{}", path.display());
            0
        }
        SettingsAction::Show => match read_settings(&path) {
            Ok(Some(text)) => {
                print!("{text}");
                0
            }
            Ok(None) => {
                println!("# no settings file at {}: every setting has its default", path.display());
                0
            }
            Err(e) => {
                eprintln!("dsdbox settings: {}: {e}", path.display());
                1
            }
        },
        SettingsAction::Reset => match reset_settings(&path) {
            Ok(true) => {
                println!("removed {}", path.display());
                0
            }
            Ok(false) => {
                println!("no settings file at {}: nothing to reset", path.display());
                0
            }
            Err(e) => {
                eprintln!("dsdbox settings: {}: {e}", path.display());
                1
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::args::Cli;
    use clap::CommandFactory;

    #[test]
    fn command_line_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn subcommands_are_the_documented_ones() {
        let names: Vec<String> = Cli::command()
            .get_subcommands()
            .filter(|c| !c.is_hide_set())
            .map(|c| c.get_name().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "copy",
                "upsample",
                "convert",
                "measure",
                "converters",
                "info",
                "isrc-submit",
                "settings"
            ]
        );
    }
}
