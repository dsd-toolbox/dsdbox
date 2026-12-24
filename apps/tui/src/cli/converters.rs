//! `dsdbox converters`: the DSD converters installed on this computer.

use super::args::ConvertersArgs;
use dsdbox_core::{Core, ReadsDsf};
use dsdbox_sacd::text::{for_terminal, json_for_terminal};

/// Prints the list. Exit code 0 also when nothing is installed: that is an answer, not an error.
pub fn list(a: &ConvertersArgs) -> i32 {
    let found = Core::new().0.find_converters();
    if a.json {
        println!("{}", json_for_terminal(&serde_json::to_string_pretty(&found).unwrap_or_default()));
        return 0;
    }
    for c in &found.converters {
        if !c.installed {
            println!("{:<8} {}", c.name, for_terminal(&c.problem));
            continue;
        }
        let version = if c.version.is_empty() { "version unknown" } else { &c.version };
        let dsf = if c.reads_dsf == ReadsDsf::Yes { "reads DSF" } else { &c.problem };
        println!(
            "{:<8} {}, {}: {}",
            c.name,
            for_terminal(version),
            for_terminal(dsf),
            for_terminal(&c.path)
        );
    }
    if !found.note.is_empty() {
        println!("\n{}", found.note);
    }
    if found.converters.iter().any(|c| !c.installed) {
        println!("\nTo install one:");
        for h in &found.help {
            println!("  {}: {}", h.text, h.command);
        }
    }
    0
}
