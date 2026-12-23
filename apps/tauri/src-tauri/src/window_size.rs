//! Remembers the window size on Linux, in place of tauri-plugin-window-state (plugins-workspace#3553).
//!
//! The plugin saves `inner_size()`, which on Wayland includes the title bar and shadow that GTK draws, and gives it
//! back to `set_size()`, which counts neither: the window grows at each start. The web view fills the window's
//! content area, so its size is the one `set_size()` takes.

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, LogicalSize, Manager, RunEvent, WindowEvent, Wry};

/// Width and height of the content in logical pixels, while the window is not maximized.
type Size = (f64, f64);

struct Remembered(Mutex<Option<Size>>);

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("window-size.json"))
}

/// The size in the file's text; `None` for anything a window cannot have.
fn parse(text: &str) -> Option<Size> {
    serde_json::from_str(text).ok().filter(usable)
}

/// GTK reports 1x1 for a web view that has not been laid out yet.
fn usable(&(w, h): &Size) -> bool {
    (2.0..=32767.0).contains(&w) && (2.0..=32767.0).contains(&h)
}

/// The size of the window's content, once the window has been laid out.
pub fn content_size(app: &AppHandle) -> Option<Size> {
    let w = app.get_webview_window("main")?;
    let scale = w.scale_factor().ok()?;
    let size = w.as_ref().bounds().ok()?.size.to_logical::<f64>(scale);
    Some((size.width, size.height)).filter(usable)
}

fn remember(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    if w.is_maximized().unwrap_or(true) || w.is_minimized().unwrap_or(true) {
        return;
    }
    if let (Some(size), Ok(mut r)) = (content_size(app), app.state::<Remembered>().0.lock()) {
        *r = Some(size);
    }
}

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("window-size")
        .setup(|app, _| {
            let saved = file(app).and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| parse(&t));
            app.manage(Remembered(Mutex::new(saved)));
            Ok(())
        })
        .on_window_ready(|window| {
            let app = window.app_handle().clone();
            let saved = app.state::<Remembered>().0.lock().ok().and_then(|r| *r);
            if let Some((w, h)) = saved {
                let _ = window.set_size(LogicalSize::new(w, h));
            }
            window.on_window_event(move |e| {
                if matches!(e, WindowEvent::Resized(_) | WindowEvent::CloseRequested { .. }) {
                    remember(&app);
                }
            });
        })
        .on_event(|app, e| {
            if let RunEvent::Exit = e {
                let size = app.state::<Remembered>().0.lock().ok().and_then(|r| *r);
                if let (Some(size), Some(f)) = (size, file(app)) {
                    let _ = f.parent().map(std::fs::create_dir_all);
                    let _ = serde_json::to_string(&size).map(|t| std::fs::write(f, t));
                }
            }
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn only_a_size_a_window_can_have_is_restored() {
        assert_eq!(parse("[1100.0,720.0]"), Some((1100.0, 720.0)));
        assert_eq!(parse("[1.0,1.0]"), None);
        assert_eq!(parse("[1100.0,-5.0]"), None);
        assert_eq!(parse("[1e300,720.0]"), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(""), None);
    }
}
