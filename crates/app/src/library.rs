//! The Library page: SACD images as folders of tracks, with the user's own sacdfs. So far it finds sacdfs, says whether
//! it is new enough, and shows how to install it.

use dsdbox_core::{InstallStep, Page, SacdfsSearch, SacdfsState};
use serde::{Deserialize, Serialize};

/// Everything the page knows. Read it through [`view`], change it through [`update`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    looking: bool,
    /// How the last search ended; `None` before the first.
    found: Option<Result<SacdfsSearch, String>>,
}

/// What the user did, or what came back from the engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Intent {
    /// The page was opened. Looks for sacdfs the first time.
    Open,
    CheckAgain,
    /// Not from the user: the answer to an effect.
    Reply(Reply),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Reply {
    /// The answer to `Effect::FindSacdfs`.
    Found(Result<SacdfsSearch, String>),
}

/// What the front end has to do now.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Effect {
    /// `Core::find_sacdfs`; answer with `Reply::Found`. It can take seconds.
    FindSacdfs,
}

/// Applies one intent.
pub fn update(mut state: State, intent: Intent) -> (State, Vec<Effect>) {
    let look = match intent {
        Intent::Open => state.found.is_none() && !state.looking,
        Intent::CheckAgain => !state.looking,
        Intent::Reply(Reply::Found(found)) => {
            state = State {
                looking: false,
                found: Some(found),
            };
            false
        }
    };
    state.looking |= look;
    let effects = if look { vec![Effect::FindSacdfs] } else { vec![] };
    (state, effects)
}

/// The page as every front end shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ViewModel {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub check_label: &'static str,
    pub can_check: bool,
    /// sacdfs is there and new enough.
    pub ready: bool,
    /// What was found, in one line.
    pub status: String,
    /// More about it; often empty.
    pub note: String,
    /// The program that was found; empty when there is none.
    pub path: String,
    /// Over the ways to install it; empty when there is nothing to install.
    pub install_title: &'static str,
    pub install: Vec<InstallStep>,
    pub install_note: &'static str,
}

pub fn view(s: &State) -> ViewModel {
    let mut v = ViewModel {
        title: Page::Library.title(),
        subtitle: Page::Library.subtitle(),
        check_label: if s.looking { "Checking…" } else { "Check again" },
        can_check: !s.looking,
        ready: false,
        status: "Looking for sacdfs…".into(),
        note: String::new(),
        path: String::new(),
        install_title: "",
        install: vec![],
        install_note: "",
    };
    let f = match &s.found {
        None => return v,
        Some(Err(e)) => {
            v.status = format!("Could not look for sacdfs: {e}");
            return v;
        }
        Some(Ok(f)) => f,
    };
    v.path = f.path.clone();
    v.install = f.install.clone();
    let (version, minimum) = (&f.version, &f.minimum);
    (v.status, v.note) = match f.state {
        SacdfsState::Ready => (
            format!("sacdfs {version} is installed."),
            "Mounting from this page comes in a later beta.".into(),
        ),
        SacdfsState::TooOld => (
            format!("sacdfs {version} is too old."),
            format!("This page needs sacdfs {minimum} or later."),
        ),
        SacdfsState::Missing => (
            "sacdfs is not installed.".into(),
            format!("sacdfs is a separate free program. This page needs sacdfs {minimum} or later."),
        ),
        SacdfsState::Unknown => (
            "sacdfs does not answer.".into(),
            format!("It was found, but {}. This page needs sacdfs {minimum} or later.", f.problem),
        ),
        SacdfsState::Sandboxed => (
            "This package of dsdbox cannot use sacdfs.".into(),
            "The Flatpak runs in a sandbox and does not see the programs installed on the system. Use one of the other packages for this page."
                .into(),
        ),
    };
    v.ready = f.state == SacdfsState::Ready;
    if v.ready {
        v.install.clear();
    }
    if !v.install.is_empty() {
        v.install_title = if f.state == SacdfsState::TooOld {
            "Update sacdfs"
        } else {
            "Install sacdfs"
        };
        v.install_note = "Then press Check again. If sacdfs is still too old then, its package source does not have the new version yet: \
                          take the file from the sacdfs release page.";
    }
    v
}
