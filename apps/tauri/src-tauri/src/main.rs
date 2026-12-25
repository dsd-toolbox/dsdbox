// dsdbox desktop app. GPL-3.0-or-later. A thin shell over dsdbox-core.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod copy_page;
mod library_page;
mod open_folder;

use copy_page::CopyPage;
use dsdbox_app::copy::{Intent, ViewModel};
use dsdbox_app::library;
use dsdbox_core::added_converters::CHECK_LIMIT;
use dsdbox_core::launch::file_arg;
use dsdbox_core::settings::{added_converters_path, runs_path};
use dsdbox_core::support_log::{log_panics, SupportLog};
use dsdbox_core::{
    AddedCheck, AddedConverters, AddedList, ConverterSearch, Core, Estimate, Event, ExistingCheck, Job, JobId, JobResult, JobSpec,
    MeasureStatus, Run, RunHistory, RunList, StartCheck, ToolKind,
};
use library_page::LibraryPage;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(target_os = "macos")]
use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{Emitter, Manager, State};

#[cfg(target_os = "linux")]
mod window_size;

struct App {
    core: Core,
    copy: CopyPage,
    library: LibraryPage,
    added: Arc<AddedConverters>,
    runs: Arc<RunHistory>,
    /// The files named by this start and by later ones, until the web view has asked for them.
    open: Mutex<VecDeque<String>>,
}

/// The log file for problem reports; `None` when it could not be opened (the app runs without it).
struct Log(Option<Arc<SupportLog>>);

fn log(app: &tauri::AppHandle, msg: &str) {
    if let Some(Log(Some(l))) = app.try_state::<Log>().as_deref() {
        l.line(msg);
    }
}

#[tauri::command]
fn take_open_file(handle: tauri::AppHandle, app: State<App>) -> Option<String> {
    let file = app.open.lock().ok().and_then(|mut o| o.pop_front());
    if file.is_some() {
        log(&handle, "the page opens the file of a start");
    }
    file
}

#[derive(Serialize)]
struct Snapshot {
    jobs: Vec<Job>,
    results: Vec<JobResult>,
}

#[tauri::command]
fn file_size(path: String) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

#[tauri::command]
async fn open_folder(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_folder::open_folder(&path))
        .await
        .map_err(|e| e.to_string())?
}

/// Shows the log file in the file manager (on Linux: opens its folder).
#[tauri::command]
async fn show_log(log: State<'_, Log>) -> Result<(), String> {
    let l = log.0.clone().ok_or("The log file could not be created.")?;
    tauri::async_runtime::spawn_blocking(move || open_folder::show_file(l.path()))
        .await
        .map_err(|e| e.to_string())?
}

/// Ends the app. Running jobs are stopped in `on_exit`, which every way out goes through.
#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

/// Every normal end comes here (Quit, the window's close button, the macOS menu): engines stop and remove their
/// partial output, and sacdfs unmounts, before the process ends.
fn on_exit(app: &tauri::AppHandle) {
    let state = app.state::<App>();
    state.library.stop();
    let clean = state.core.shutdown(Duration::from_secs(3));
    log(app, if clean { "stop" } else { "stop: a job did not end in time" });
    if !state.library.stopped(Duration::from_secs(3)) {
        log(app, "stop: sacdfs is still unmounting");
    }
}

#[tauri::command]
fn demo_files() -> Vec<String> {
    // Screenshot/test helper: DSDTB_DEMO is a path-separated list of files to preload.
    std::env::var("DSDTB_DEMO")
        .map(|v| std::env::split_paths(&v).map(|p| p.to_string_lossy().into_owned()).collect())
        .unwrap_or_default()
}

#[tauri::command]
fn default_output() -> String {
    dsdbox_core::default_output_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn snapshot(app: State<App>) -> Snapshot {
    Snapshot {
        jobs: app.core.jobs(),
        results: app.core.results(),
    }
}

#[tauri::command]
fn submit(app: State<App>, spec: JobSpec) -> JobId {
    app.core.submit(spec)
}

#[tauri::command]
fn cancel(app: State<App>, id: JobId) {
    app.core.cancel(id)
}

#[tauri::command]
fn cancel_all(app: State<App>) {
    app.core.cancel_all()
}

#[tauri::command]
fn remove_job(app: State<App>, id: JobId) {
    app.core.remove(id)
}

#[tauri::command]
fn retry(app: State<App>, id: JobId) -> Option<JobId> {
    app.core.retry(id)
}

// The Copy a disc page: the web view sends what the user did and draws the view it gets back (event `copy-view`).

#[tauri::command]
fn copy_view(app: State<App>) -> ViewModel {
    app.copy.view()
}

#[tauri::command]
fn dispatch(handle: tauri::AppHandle, app: State<App>, intent: Intent) -> Result<(), String> {
    if matches!(intent, Intent::Reply(_)) {
        return Err("Only the engine answers.".into());
    }
    app.copy.send(&handle, intent);
    Ok(())
}

// The Library page, in the same way (event `library-view`).

#[tauri::command]
fn library_view(app: State<App>) -> library::ViewModel {
    app.library.view()
}

#[tauri::command]
fn library_dispatch(handle: tauri::AppHandle, app: State<App>, intent: library::Intent) -> Result<(), String> {
    if matches!(intent, library::Intent::Reply(_)) {
        return Err("Only the engine answers.".into());
    }
    app.library.send(&handle, intent);
    Ok(())
}

#[tauri::command]
async fn check_existing(app: State<'_, App>, specs: Vec<JobSpec>) -> Result<ExistingCheck, String> {
    let core = app.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.check_existing(&specs))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn estimate(app: State<'_, App>, specs: Vec<JobSpec>) -> Result<Estimate, String> {
    let core = app.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.estimate(&specs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_start(app: State<'_, App>, specs: Vec<JobSpec>) -> Result<StartCheck, String> {
    let core = app.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.check_start(&specs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn find_converters(app: State<'_, App>) -> Result<ConverterSearch, String> {
    let core = app.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.find_converters())
        .await
        .map_err(|e| e.to_string())
}

// The converters the user added. The page sends a kind, an id or a hash, never a path, and gets none back.

/// Runs `f` off the UI thread: it reads or starts whole programs.
async fn with_added<T: Send + 'static>(
    app: State<'_, App>,
    f: impl FnOnce(&AddedConverters) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let added = app.added.clone();
    tauri::async_runtime::spawn_blocking(move || f(&added))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn added_converters(app: State<'_, App>) -> Result<AddedList, String> {
    with_added(app, |a| a.list()).await
}

/// Opens the system's file window here, not in the page, so that the page never holds the path.
#[tauri::command]
async fn add_converter(window: tauri::Window, app: State<'_, App>, kind: ToolKind) -> Result<Option<u32>, String> {
    use tauri_plugin_dialog::DialogExt;
    with_added(app, move |a| {
        a.add(kind, || {
            let d = window.dialog().file().set_title("Choose a converter program");
            // As the plugin's own open command does: on Linux the portal gets no parent window.
            #[cfg(any(windows, target_os = "macos"))]
            let d = d.set_parent(&window);
            #[cfg(windows)]
            let d = d.add_filter("Programs", &["exe"]);
            d.blocking_pick_file().and_then(|p| p.into_path().ok())
        })
    })
    .await
}

#[tauri::command]
async fn allow_converter(app: State<'_, App>, id: u32, sha256: String) -> Result<(), String> {
    with_added(app, move |a| a.allow(id, &sha256)).await
}

#[tauri::command]
async fn check_converter(app: State<'_, App>, id: u32) -> Result<AddedCheck, String> {
    with_added(app, move |a| a.check(id, CHECK_LIMIT)).await
}

#[tauri::command]
async fn remove_converter(app: State<'_, App>, id: u32) -> Result<(), String> {
    with_added(app, move |a| a.remove(id)).await
}

// The kept runs. A run is named by its number; the page sends no path.

/// Runs `f` off the UI thread: a change writes the whole list to the disk.
async fn with_runs<T: Send + 'static>(
    app: State<'_, App>,
    f: impl FnOnce(&RunHistory) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let runs = app.runs.clone();
    tauri::async_runtime::spawn_blocking(move || f(&runs))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn runs(app: State<'_, App>) -> Result<RunList, String> {
    with_runs(app, |r| Ok(r.list())).await
}

#[tauri::command]
async fn run(app: State<'_, App>, id: u64) -> Result<Run, String> {
    with_runs(app, move |r| r.get(id)).await
}

#[tauri::command]
async fn open_run_folder(app: State<'_, App>, id: u64) -> Result<(), String> {
    with_runs(app, move |r| open_folder::open_folder(&r.get(id)?.result.out_dir)).await
}

#[tauri::command]
async fn rename_run(app: State<'_, App>, id: u64, name: String) -> Result<String, String> {
    with_runs(app, move |r| r.rename(id, &name)).await
}

#[tauri::command]
async fn remove_run(app: State<'_, App>, id: u64) -> Result<(), String> {
    with_runs(app, move |r| r.remove(id)).await
}

#[tauri::command]
async fn set_keep_runs(app: State<'_, App>, keep: u32) -> Result<(), String> {
    with_runs(app, move |r| r.set_keep(keep)).await
}

#[tauri::command]
async fn remove_old_runs(app: State<'_, App>, agreed: usize) -> Result<usize, String> {
    with_runs(app, move |r| r.remove_oldest(agreed)).await
}

#[tauri::command]
async fn set_welcomed(app: State<'_, App>) -> Result<(), String> {
    with_runs(app, |r| r.set_welcomed()).await
}

#[tauri::command]
fn measure_status(app: State<App>) -> MeasureStatus {
    app.core.measure_status()
}

/// WebKitGTK's DMABUF renderer gives a blank or broken window on the proprietary NVIDIA driver (seen on Wayland and
/// X11 alike). Tauri and wry do not guard against it, so turn the renderer off when an NVIDIA kernel module is
/// loaded, before the web view starts. An explicit setting by the user wins.
#[cfg(target_os = "linux")]
fn nvidia_dmabuf_guard() {
    let nvidia = std::path::Path::new("/proc/driver/nvidia").exists() || std::path::Path::new("/sys/module/nvidia").exists();
    if nvidia && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: called first thing in main, before any other thread exists.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
}

// ---- minimum window size: 960x640 times the system text scale
// The window is resizable and remembers its size. Content never changes it (lists scroll). The one time the app
// resizes it is when a larger text size raises the minimum above the current size.
const MIN: (f64, f64) = (960.0, 640.0);

/// The system text scale: GNOME and KDE through the settings portal (works inside Flatpak), Windows from "Make
/// text bigger", 1 elsewhere.
fn text_scale() -> f64 {
    let f = {
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.portal.Desktop",
                    "--object-path",
                    "/org/freedesktop/portal/desktop",
                    "--method",
                    "org.freedesktop.portal.Settings.Read",
                    "org.gnome.desktop.interface",
                    "text-scaling-factor",
                ])
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .and_then(|t| parse_scale(&t))
        }
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("reg")
                .args(["query", r"HKCU\Software\Microsoft\Accessibility", "/v", "TextScaleFactor"])
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .and_then(|t| {
                    t.split_whitespace()
                        .last()
                        .and_then(|v| v.trim_start_matches("0x").parse::<f64>().ok())
                })
                .map(|p| p / 100.0)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            None::<f64>
        }
    };
    f.filter(|f| f.is_finite()).unwrap_or(1.0).clamp(1.0, 3.0)
}

/// The number in a portal answer such as `(<<1.25>>,)`.
#[cfg(any(target_os = "linux", test))]
fn parse_scale(answer: &str) -> Option<f64> {
    let t: String = answer.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    t.parse().ok()
}

/// The minimum size for a text factor, cut to the work area (logical pixels).
fn min_size(factor: f64, avail: Option<(f64, f64)>) -> (f64, f64) {
    let (mut w, mut h) = ((MIN.0 * factor).round(), (MIN.1 * factor).round());
    if let Some((aw, ah)) = avail {
        w = w.min(aw);
        h = h.min(ah);
    }
    (w, h)
}

fn apply_min_size(app: &tauri::AppHandle, factor: f64) {
    use tauri::LogicalSize;
    let Some(w) = app.get_webview_window("main") else { return };
    let scale = w.scale_factor().unwrap_or(1.0);
    let avail = w.current_monitor().ok().flatten().map(|m| {
        let r = m.work_area();
        (f64::from(r.size.width) / scale, f64::from(r.size.height) / scale)
    });
    let (mw, mh) = min_size(factor, avail);
    let _ = w.set_min_size(Some(LogicalSize::new(mw, mh)));
    // only a raised minimum moves the size
    #[cfg(target_os = "linux")]
    let content = window_size::content_size(app);
    #[cfg(not(target_os = "linux"))]
    let content = None;
    let inner = || {
        w.inner_size()
            .ok()
            .map(|s| (f64::from(s.width) / scale, f64::from(s.height) / scale))
    };
    if let Some((cw, ch)) = content.or_else(inner) {
        if cw < mw || ch < mh {
            let _ = w.set_size(LogicalSize::new(cw.max(mw), ch.max(mh)));
        }
    }
}

/// The parts of the window's state the window-state plugin keeps. On Linux `window_size` keeps the size.
fn state_flags() -> tauri_plugin_window_state::StateFlags {
    use tauri_plugin_window_state::StateFlags;
    if cfg!(target_os = "linux") {
        StateFlags::MAXIMIZED
    } else {
        StateFlags::SIZE | StateFlags::MAXIMIZED
    }
}

/// Whether `url` is one of the app's own pages: `tauri://localhost`, on Windows `http(s)://tauri.localhost`.
fn is_app_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => cfg!(windows) && url.host_str() == Some("tauri.localhost") && url.port().is_none(),
        _ => false,
    }
}

/// Keeps the window on the app's own pages. A link dropped on the window would otherwise load in it on Linux
/// (tauri#15721); a content security policy does not cover that.
fn stay_in_app() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("stay-in-app")
        .on_navigation(|_, url| is_app_url(url))
        .build()
}

fn main() {
    // Started by Windows at login: no window, only sacdfs.
    #[cfg(windows)]
    if std::env::args_os().nth(1).is_some_and(|a| a == dsdbox_core::login::ARGUMENT) {
        let started = dsdbox_core::LoginEntry::of_user().is_some_and(|e| e.start().is_ok());
        std::process::exit(i32::from(!started));
    }
    #[cfg(target_os = "linux")]
    nvidia_dmabuf_guard();
    let (core, rx) = Core::new();
    let history = Arc::new(RunHistory::open(runs_path()));
    core.keep_runs(history.clone());
    // args_os: a file name that is not Unicode must not end the app before it has a window
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let open = file_arg(&args, &cwd.to_string_lossy());
    let builder = tauri::Builder::default();
    // First of all plugins: a second start ends here, before it touches the log file.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        log(app, "second start: showing the open window");
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.set_focus();
            // Kept, not sent: a page that is still loading does not hear the event, and asks once it has loaded.
            if let (Some(f), Some(state)) = (file_arg(&args, &cwd), app.try_state::<App>()) {
                if let Ok(mut open) = state.open.lock() {
                    open.push_back(f);
                }
                let _ = w.emit("open-file", ());
            }
        }
    }));
    // Before window-state, so that the size is set before the window is maximized.
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(window_size::plugin());
    builder
        .plugin(stay_in_app())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(state_flags())
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(App {
            core,
            copy: CopyPage::new(dsdbox_core::default_output_dir(), dsdbox_core::CAN_LISTEN),
            library: LibraryPage::default(),
            added: Arc::new(AddedConverters::new(added_converters_path())),
            runs: history,
            open: Mutex::new(open.into_iter().collect()),
        })
        .invoke_handler(tauri::generate_handler![
            file_size,
            open_folder,
            show_log,
            quit,
            default_output,
            demo_files,
            snapshot,
            submit,
            cancel,
            cancel_all,
            remove_job,
            retry,
            copy_view,
            dispatch,
            library_view,
            library_dispatch,
            take_open_file,
            check_existing,
            estimate,
            check_start,
            measure_status,
            find_converters,
            added_converters,
            add_converter,
            allow_converter,
            check_converter,
            remove_converter,
            runs,
            run,
            open_run_folder,
            rename_run,
            remove_run,
            set_keep_runs,
            remove_old_runs,
            set_welcomed
        ])
        .setup(move |app| {
            let l = app.path().app_log_dir().ok().and_then(|d| SupportLog::open(&d).ok()).map(Arc::new);
            if let Some(l) = &l {
                log_panics(l.clone());
                let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
                l.line(&format!("start: version {}, {os} {arch}", app.package_info().version));
            }
            app.manage(Log(l.clone()));
            // The File menu is only a set of shortcuts (the pages have their own buttons): macOS expects a menu,
            // everywhere else the web view handles Ctrl+O and Ctrl+Shift+O and About sits in the sidebar.
            #[cfg(target_os = "macos")]
            {
                let add = MenuItemBuilder::with_id("add", "Add files…")
                    .accelerator("CmdOrCtrl+O")
                    .build(app)?;
                let out = MenuItemBuilder::with_id("out", "Choose output folder…")
                    .accelerator("CmdOrCtrl+Shift+O")
                    .build(app)?;
                let about = MenuItemBuilder::with_id("about", "About dsdbox").build(app)?;
                let file = SubmenuBuilder::new(app, "File").item(&add).item(&out).separator().quit().build()?;
                let help = SubmenuBuilder::new(app, "Help").item(&about).build()?;
                let menu = MenuBuilder::new(app).items(&[&file, &help]).build()?;
                app.set_menu(menu)?;
            }
            // Set the minimum size for the text size now, and again whenever the setting changes.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut last = 0.0;
                loop {
                    let f = text_scale();
                    if (f - last).abs() > f64::EPSILON {
                        last = f;
                        let h = handle.clone();
                        let _ = handle.run_on_main_thread(move || apply_min_size(&h, f));
                    }
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            });
            // Forward core events to the web view.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // The channel lives as long as the app, so the loop ends only when something broke. The page then says
                // so, instead of showing progress that no longer moves.
                let forward = std::panic::AssertUnwindSafe(|| {
                    for ev in rx {
                        if let Some(l) = &l {
                            l.event(&ev);
                        }
                        let copy_news = copy_page::reply(&ev);
                        let name = match &ev {
                            Event::Job(_) => Some("job"),
                            Event::Result(_) => Some("result"),
                            Event::Removed(_) => Some("removed"),
                            Event::Lookup(_) | Event::Play(_) => None, // only the Copy a disc page asks for these
                        };
                        if let Some(name) = name {
                            let _ = handle.emit(name, ev);
                        }
                        if let Some(news) = copy_news {
                            handle.state::<App>().copy.send(&handle, Intent::Reply(news));
                        }
                    }
                });
                let _ = std::panic::catch_unwind(forward);
                log(&handle, "internal error: the engine's events ended");
                let _ = handle.emit("stopped", ());
            });
            Ok(())
        })
        .on_menu_event(|app, ev| {
            let id = ev.id().as_ref().to_string();
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.emit("menu", id);
            }
        })
        .build(tauri::generate_context!())
        .expect("error while starting dsdbox")
        .run(|app, ev| {
            if let tauri::RunEvent::Exit = ev {
                on_exit(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_has_a_policy_that_stops_inline_script() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let csp = conf["app"]["security"]["csp"].as_str().expect("a content security policy is set");
        let directives: Vec<&str> = csp.split(';').map(str::trim).collect();
        assert!(directives.contains(&"default-src 'self'"));
        // Without a script-src of its own, script falls back to default-src: only the app's own files run.
        assert!(!csp.contains("script-src") && !csp.contains("unsafe-eval"));
    }

    #[test]
    fn the_window_opens_only_the_apps_own_pages() {
        let ok = |u: &str| is_app_url(&tauri::Url::parse(u).unwrap());
        assert!(ok("tauri://localhost"));
        assert!(ok("tauri://localhost/index.html#main"));
        assert_eq!(ok("http://tauri.localhost/"), cfg!(windows));
        for u in [
            "https://example.org/",
            "http://localhost/",
            "http://tauri.localhost.example.org/",
            "http://tauri.localhost:8080/",
            "tauri://example.org/",
            "file:///etc/hostname",
            "data:text/html,x",
            "about:blank",
        ] {
            assert!(!ok(u), "{u}");
        }
    }

    #[test]
    fn the_portal_answer_is_read() {
        assert_eq!(parse_scale("(<<1.25>>,)\n"), Some(1.25));
        assert_eq!(parse_scale("(<<1.0>>,)"), Some(1.0));
        assert_eq!(parse_scale("Error"), None);
    }

    #[test]
    fn the_minimum_size_follows_the_text_factor() {
        assert_eq!(min_size(1.0, None), (960.0, 640.0));
        assert_eq!(min_size(1.25, None), (1200.0, 800.0));
        assert_eq!(min_size(1.5, None), (1440.0, 960.0));
    }

    #[test]
    fn the_minimum_never_exceeds_the_work_area() {
        assert_eq!(min_size(1.5, Some((1366.0, 728.0))), (1366.0, 728.0));
    }
}
