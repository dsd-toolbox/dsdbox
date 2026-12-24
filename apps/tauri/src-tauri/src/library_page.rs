//! The Library page: `dsdbox_app::library` decides. This side keeps the page's state, runs the effects on the core and
//! sends the web view the page after each change.

use crate::App;
use dsdbox_app::library::{self, Effect, Intent, Reply, ViewModel};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
pub struct LibraryPage(Mutex<library::State>);

impl LibraryPage {
    fn state(&self) -> MutexGuard<'_, library::State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn view(&self) -> ViewModel {
        library::view(&self.state())
    }

    /// Applies one intent and shows the page. The state stays locked all the while, so views go out in order.
    pub fn send(&self, app: &AppHandle, intent: Intent) {
        let mut state = self.state();
        let (next, effects) = library::update(state.clone(), intent);
        *state = next;
        effects.into_iter().for_each(|e| run(app, e));
        let _ = app.emit("library-view", library::view(&state));
    }
}

/// Runs an effect and never waits; the answer comes through `LibraryPage::send`.
fn run(app: &AppHandle, effect: Effect) {
    let handle = app.clone();
    match effect {
        Effect::FindSacdfs => std::thread::spawn(move || {
            let app = handle.state::<App>();
            // without an answer the page would look for ever
            let found = catch_unwind(AssertUnwindSafe(|| app.core.find_sacdfs())).map_err(|_| "unexpected error".into());
            app.library.send(&handle, Intent::Reply(Reply::Found(found)));
        }),
    };
}
