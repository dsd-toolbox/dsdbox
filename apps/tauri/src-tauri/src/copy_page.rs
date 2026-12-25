//! The Copy a disc page: `dsdbox_app::copy` decides. This side keeps the page's state, runs the effects on the core and
//! tells the web view what the page looks like now.

use crate::App;
use dsdbox_app::copy::{self, Effect, Intent, ProgressView, Reply, Source, ViewModel};
use dsdbox_core::{Core, DiscInfo, Event, JobKind};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Manager};

/// What the page needs around it: the window and the core, or a test.
pub trait Front {
    fn show_view(&self, view: &ViewModel);
    /// Nothing but the progress changed. Apart from `show_view`, which may carry a cover of some hundred kB.
    fn show_progress(&self, progress: &ProgressView);
    /// Runs an effect and never waits. Returns what is answered at once; a later answer comes through `CopyPage::send`.
    fn run(&self, effect: Effect) -> Option<Reply>;
}

pub struct CopyPage(Mutex<copy::State>);

impl CopyPage {
    /// `listening`: the tracks can be played.
    pub fn new(out_dir: PathBuf, listening: bool) -> Self {
        CopyPage(Mutex::new(copy::State::new(out_dir).with_listening(listening)))
    }

    fn state(&self) -> MutexGuard<'_, copy::State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn view(&self) -> ViewModel {
        copy::view(&self.state())
    }

    /// Applies one intent and what is answered to it at once, then shows the page if it changed. The state stays locked
    /// all the while: views go out in order, and `Reply::Submitted` comes before any news of that job.
    pub fn send(&self, front: &impl Front, intent: Intent) {
        let mut state = self.state();
        let mut before = copy::view(&state);
        let mut todo = VecDeque::from([intent]);
        while let Some(intent) = todo.pop_front() {
            let (next, effects) = copy::update(state.clone(), intent);
            *state = next;
            todo.extend(effects.into_iter().filter_map(|e| front.run(e)).map(Intent::Reply));
        }
        let now = copy::view(&state);
        if now == before {
            return;
        }
        if let (Some(p), true) = (&now.progress, before.progress.is_some()) {
            before.progress = Some(p.clone());
            if now == before {
                return front.show_progress(p);
            }
        }
        front.show_view(&now);
    }
}

/// What an event of the core means for the page; `None` when it is about another page.
pub fn reply(ev: &Event) -> Option<Reply> {
    let is_copy = |kind| matches!(kind, JobKind::DiscIso | JobKind::DiscPs3);
    match ev {
        Event::Job(j) if is_copy(j.kind) => Some(Reply::Job(j.clone())),
        Event::Result(r) if is_copy(r.kind) => Some(Reply::Finished(r.clone())),
        Event::Lookup(i) => Some(Reply::Lookup(i.clone())),
        Event::Play(p) => Some(Reply::Play(p.clone())),
        Event::Job(_) | Event::Result(_) | Event::Removed(_) => None,
    }
}

impl Front for AppHandle {
    fn show_view(&self, view: &ViewModel) {
        let _ = self.emit("copy-view", view);
    }

    fn show_progress(&self, progress: &ProgressView) {
        let _ = self.emit("copy-progress", progress);
    }

    fn run(&self, effect: Effect) -> Option<Reply> {
        let app = self.state::<App>();
        let core = &app.core;
        match effect {
            Effect::Probe { request, source } => answer(self, move |core| Reply::Probed {
                request,
                result: guarded(|| probe(core, &source)),
            }),
            Effect::Lookup(Source::Iso(path)) => core.lookup_iso(&path),
            Effect::Lookup(Source::Ps3 { host, port }) => core.lookup_ps3(&host, port),
            Effect::CancelLookup(key) => core.lookup_cancel(&key),
            Effect::CheckExisting { request, spec } => answer(self, move |core| Reply::Checked {
                request,
                result: guarded(|| core.check_existing(&[spec])),
            }),
            Effect::Submit(spec) => return Some(Reply::Submitted(core.submit(spec))),
            Effect::Cancel(id) => core.cancel(id),
            Effect::Play {
                request,
                source,
                area,
                track,
            } => match source {
                Source::Iso(path) => core.play_iso(request, &path, area, track),
                Source::Ps3 { host, port } => core.play_ps3(request, &host, port, area, track),
            },
            Effect::StopPlaying => core.stop_playing(),
            Effect::Notice(text) => {
                let _ = self.emit("notice", text);
            }
        }
        None
    }
}

/// Finds a reply on a thread of its own: it can take seconds, or minutes while a lookup runs.
fn answer(app: &AppHandle, find: impl FnOnce(&Core) -> Reply + Send + 'static) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let reply = find(&app.core);
        app.copy.send(&handle, Intent::Reply(reply));
    });
}

/// A reader that panics on a damaged disc fails the request; without an answer the page would wait for ever.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("unexpected error while reading the disc".into()))
}

fn probe(core: &Core, source: &Source) -> Result<DiscInfo, String> {
    match source {
        Source::Iso(path) => core.probe_iso(path),
        Source::Ps3 { host, port } => {
            let status = core.ps3_status(host, *port);
            if !status.reachable {
                Err(status.message)
            } else if !status.tool.installed {
                Err(status.tool.problem)
            } else {
                core.probe_ps3(host, *port)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsdbox_core::{Job, JobSpec, JobState};
    use serde_json::{json, Value};
    use std::cell::RefCell;

    /// A web view that remembers what it was told, in JSON as the real one gets it. `job` is the id a submit is answered with.
    #[derive(Default)]
    struct Web {
        view: RefCell<Value>,
        told: RefCell<Vec<&'static str>>,
        effects: RefCell<Vec<Value>>,
        job: Option<u64>,
    }

    impl Front for Web {
        fn show_view(&self, view: &ViewModel) {
            *self.view.borrow_mut() = serde_json::to_value(view).unwrap();
            self.told.borrow_mut().push("view");
        }
        fn show_progress(&self, progress: &ProgressView) {
            self.view.borrow_mut()["progress"] = serde_json::to_value(progress).unwrap();
            self.told.borrow_mut().push("progress");
        }
        fn run(&self, effect: Effect) -> Option<Reply> {
            self.effects.borrow_mut().push(serde_json::to_value(&effect).unwrap());
            matches!(effect, Effect::Submit(_))
                .then_some(self.job)
                .flatten()
                .map(Reply::Submitted)
        }
    }

    fn intent(v: Value) -> Intent {
        serde_json::from_value(v).unwrap()
    }

    /// The terminal app runs the same script (`the_page_shows_what_the_desktop_app_shows` in apps/tui), and the web page's
    /// tests draw its views.
    #[test]
    fn the_page_shows_what_the_terminal_app_shows() {
        let script: Value = serde_json::from_str(include_str!("../../../../crates/app/tests/parity/copy.json")).unwrap();
        let page = CopyPage::new("/music".into(), true);
        let web = Web::default();
        let mut want = script["start"].clone();
        *web.view.borrow_mut() = serde_json::to_value(page.view()).unwrap();
        assert_eq!(*web.view.borrow(), want);
        for step in script["steps"].as_array().unwrap() {
            page.send(&web, intent(step["intent"].clone()));
            for (key, value) in step["changes"].as_object().unwrap() {
                want[key] = value.clone();
            }
            assert_eq!(*web.view.borrow(), want, "after {}", step["intent"]);
        }
    }

    #[test]
    fn a_submitted_job_is_known_before_its_news_and_progress_travels_alone() {
        let page = CopyPage::new("/music".into(), false);
        let web = Web {
            job: Some(7),
            ..Web::default()
        };
        page.send(&web, intent(json!({"type": "load_iso", "data": "/a.iso"})));
        let disc = json!({"title": "A", "areas": [{"area": "stereo", "channels": 2, "tracks": []}]});
        page.send(
            &web,
            intent(json!({"type": "reply", "data": {"type": "probed", "data": {"request": 1, "result": {"Ok": disc}}}})),
        );
        page.send(&web, intent(json!({"type": "copy"})));
        let none = json!({"total": 1, "existing": 0, "folder": ""});
        page.send(
            &web,
            intent(json!({"type": "reply", "data": {"type": "checked", "data": {"request": 2, "result": {"Ok": none}}}})),
        );
        let effects = web.effects.borrow().clone();
        let spec: JobSpec = serde_json::from_value(effects.last().unwrap()["data"].clone()).unwrap();
        web.told.borrow_mut().clear();
        let job = Job {
            id: 7,
            kind: spec.kind(),
            name: "a.iso".into(),
            input: "/a.iso".into(),
            preset: "DSF".into(),
            spec,
            state: JobState::Running,
            pct: 41.6,
            message: String::new(),
            elapsed_ms: 1,
            left: String::new(),
        };
        page.send(&web, Intent::Reply(reply(&Event::Job(job)).unwrap()));
        assert_eq!(*web.told.borrow(), ["progress"]);
        assert_eq!(web.view.borrow()["progress"]["label"], "42%");
        page.send(&web, Intent::CancelCopy);
        assert_eq!(web.effects.borrow().last().unwrap(), &json!({"type": "cancel", "data": 7}));
    }

    #[test]
    fn a_reader_that_panics_still_answers() {
        assert!(guarded::<()>(|| panic!("damaged")).is_err());
    }
}
