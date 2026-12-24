//! The app model behind every dsdbox front end: what a page knows, what the user can do on it, what happens then,
//! and the words for it.
//!
//! Each page is a module with the same four parts:
//!
//! - `State`: everything the page knows;
//! - `Intent`: what the user did, or (`Intent::Reply`) what came back from the engine;
//! - `update(state, intent) -> (state, effects)`: the only place that decides anything;
//! - `view(&state) -> ViewModel`: what to show, texts included.
//!
//! The crate does no I/O and starts no thread. An `Effect` is a request: the front end runs it with
//! `dsdbox_core::Core`, off its UI thread where the core says so, and feeds the answer back as a reply. The state,
//! the intents and the view are `serde` types, so a web view can take them as JSON.

#![forbid(unsafe_code)]

pub mod copy;
pub mod library;
