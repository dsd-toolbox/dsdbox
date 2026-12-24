//! dsdbox terminal app. GPL-3.0-or-later.
mod app;
mod cli;
mod core_engine;
mod engine;
mod fsbrowse;
mod lineedit;
mod model;
mod runs;
mod snapshot;
mod ui;
mod upsample;

use app::App;
use cli::args::Cli;
use dsdbox_app::copy::Intent;
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use ratatui::crossterm::execute;
use std::io::IsTerminal;
use std::time::{Duration, Instant};

pub fn default_out() -> String {
    dsdbox_core::default_output_dir().display().to_string()
}

/// True when the locale does not promise UTF-8 (LC_ALL, then LC_CTYPE, then LANG; none set means C).
pub fn locale_is_ascii() -> bool {
    for v in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(s) = std::env::var(v) {
            if !s.is_empty() {
                let l = s.to_lowercase();
                return !(l.contains("utf-8") || l.contains("utf8"));
            }
        }
    }
    true
}

pub fn build_app(engine: Box<dyn engine::Engine>, files: &[String], ascii: bool) -> App {
    let color = std::env::var_os("NO_COLOR").map(|v| v.is_empty()).unwrap_or(true);
    let mut m = model::Model::new(engine, default_out());
    let mut iso = None;
    for p in files {
        if p.to_lowercase().ends_with(".iso") {
            iso = Some(p);
            continue;
        }
        let _ = m.convert.add(p);
        let _ = m.upsample.add(p);
    }
    // A disc image opens Copy a disc, loaded.
    if let Some(p) = iso {
        m.page = model::Page::Disc;
        m.send(Intent::LoadIso(p.into()));
    }
    App::new(m, color, ascii)
}

pub fn make_engine(demo: bool) -> Box<dyn engine::Engine> {
    if demo {
        Box::new(engine::FakeEngine::new())
    } else {
        let runs = dsdbox_core::RunHistory::open(dsdbox_core::settings::runs_path());
        Box::new(core_engine::CoreEngine::new(runs))
    }
}

/// The first argument that names nothing: neither a command (clap has taken those out) nor a file. A path that
/// cannot be looked at (no permission) is not called missing; the page that opens it says why.
fn missing_file(files: &[String]) -> Option<&String> {
    let denied = std::io::ErrorKind::PermissionDenied;
    files.iter().find(|f| std::fs::metadata(f).is_err_and(|e| e.kind() != denied))
}

/// A call that cannot be carried out: one line on standard error, exit status 2 as for clap's own errors.
fn usage_error(message: &str) -> ! {
    eprintln!("dsdbox: {message}");
    std::process::exit(2);
}

fn main() -> std::io::Result<()> {
    let cli = <Cli as clap::Parser>::parse();
    if let Some(cmd) = cli.cmd {
        std::process::exit(cli::run(cmd));
    }
    let (dump, out, args, ascii_flag, demo) = (cli.dump, cli.out, cli.files, cli.ascii, cli.demo);
    let ascii = ascii_flag || locale_is_ascii();
    // The simulation takes made-up names.
    if let Some(f) = missing_file(&args).filter(|_| !demo) {
        let name = dsdbox_sacd::text::for_terminal(f);
        usage_error(&format!("'{name}' is neither a command nor an existing file (see dsdbox --help)"));
    }
    if let Some(dir) = dump {
        return snapshot::dump(&dir, &args, ascii_flag, demo);
    }
    if !std::io::stdout().is_terminal() {
        usage_error("the terminal app needs a terminal on standard output (dsdbox --help lists the commands for scripts)");
    }
    let mut app = build_app(make_engine(demo), &args, ascii);
    if let Some(o) = out {
        app.model.set_out_dir(o);
    }
    app.open_enabled = true;
    // not in front of a file the user has just opened
    app.greet = args.is_empty() && !demo;
    let mut term = match ratatui::try_init() {
        Ok(t) => t,
        Err(e) => {
            let _ = ratatui::try_restore();
            usage_error(&format!("cannot start the terminal app on this terminal: {e}"));
        }
    };
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let res = run(&mut term, &mut app);
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    res
}

fn run(term: &mut ratatui::DefaultTerminal, app: &mut App) -> std::io::Result<()> {
    let mut last = Instant::now();
    let mut dirty = true;
    while !app.quit {
        if dirty {
            term.draw(|f| ui::draw(f, app))?;
            dirty = false;
        }
        let wait = if app.model.busy() || app.model.runs.waiting > 0 {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(250)
        };
        if event::poll(wait)? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => app.key(k),
                Event::Mouse(m) => app.mouse(m),
                Event::Resize(..) => {}
                _ => {}
            }
            dirty = true;
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_millis() as u64;
        if dt >= 40 {
            last = now;
            // idle too: the MusicBrainz lookup of a listed disc brings news on its own
            let active = app.model.busy() || app.toast.is_some();
            dirty |= app.tick(dt) || active;
        }
    }
    Ok(())
}
