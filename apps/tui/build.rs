//! Writes the man page and the shell completions of `dsdbox` from its clap definition, into
//! `<target profile dir>/dsdbox-extras/share/...` in the layout the packages install (and a copy in OUT_DIR).

use clap::CommandFactory;
use clap_complete::{generate_to, Shell};
use std::path::{Path, PathBuf};

#[path = "src/cli/args.rs"]
mod args;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src/cli/args.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    // OUT_DIR is <target>/<profile>/build/<crate>-<hash>/out (newer cargo: build/<crate>/<hash>/out):
    // the profile folder is the parent of the `build` folder.
    let profile_dir = out
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| out.clone());
    let share = profile_dir.join("dsdbox-extras").join("share");
    let mut cmd = args::Cli::command();
    cmd.build();

    let man = share.join("man").join("man1");
    std::fs::create_dir_all(&man)?;
    let mut page = Vec::new();
    clap_mangen::Man::new(cmd.clone()).render(&mut page)?;
    std::fs::write(man.join("dsdbox.1"), &page)?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set() && s.get_name() != "help") {
        let name: &'static str = Box::leak(format!("dsdbox-{}", sub.get_name()).into_boxed_str());
        let mut p = Vec::new();
        clap_mangen::Man::new(sub.clone().name(name).bin_name(name)).render(&mut p)?;
        std::fs::write(man.join(format!("{name}.1")), p)?;
    }

    for (shell, dir) in [
        (Shell::Bash, "bash-completion/completions"),
        (Shell::Zsh, "zsh/site-functions"),
        (Shell::Fish, "fish/vendor_completions.d"),
        (Shell::PowerShell, "dsdbox/completions"),
    ] {
        let d = share.join(dir);
        std::fs::create_dir_all(&d)?;
        let file = generate_to(shell, &mut cmd.clone(), "dsdbox", &d)?;
        // bash loads completions/<command>, with no extension
        if shell == Shell::Bash {
            std::fs::rename(&file, d.join("dsdbox"))?;
        }
    }
    std::fs::write(out.join("dsdbox.1"), &page)?;
    Ok(())
}
