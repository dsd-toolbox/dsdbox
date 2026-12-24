//! The MusicBrainz lookup of a disc, started when the disc is loaded and kept per disc, so the copy
//! that follows reuses the match and the cover and never asks the service twice.
//!
//! The cache is process-wide, keyed by where the disc is ([`key_iso`], [`key_ps3`]). Another disc can turn up in the
//! same place, so each listing says which disc is there now ([`listed`]), and the copy checks it once more.

use super::Ctx;
use crate::model::{LookupInfo, LookupStatus};
use dsdbox_sacd::musicbrainz::credit_name;
use dsdbox_sacd::{lookup_areas, Areas, CancelToken, IsoSource, Options, Prefetched, Ps3Source};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// The key of the disc in an ISO: `LookupInfo::key`, `Core::lookup_cancel`.
pub fn key_iso(path: &Path) -> String {
    format!("iso:{}", path.display())
}

/// The key of the disc in a PS3.
pub fn key_ps3(host: &str, port: u16) -> String {
    format!("ps3:{host}:{port}")
}

/// What a lookup reads the disc from.
#[derive(Clone, Debug)]
pub enum Source {
    Iso(PathBuf),
    Ps3(String, u16),
}

impl Source {
    pub fn key(&self) -> String {
        match self {
            Source::Iso(p) => key_iso(p),
            Source::Ps3(h, p) => key_ps3(h, *p),
        }
    }
}

enum State {
    Running,
    Done(Arc<Prefetched>),
}

struct Entry {
    state: Mutex<State>,
    cv: Condvar,
    token: CancelToken,
    /// The disc listed when the lookup started, if one was.
    listed: Option<String>,
}

impl Entry {
    /// Tells the lookup to stop, and a copy that waits for it not to.
    fn drop_it(&self) {
        self.token.cancel();
        self.cv.notify_all();
    }
}

#[derive(Default)]
struct Cache {
    lookups: HashMap<String, Arc<Entry>>,
    /// The disc last listed under each key: its `dsdbox_sacd::info::fingerprint`.
    listed: HashMap<String, String>,
}

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn lookup_options() -> Options {
    Options {
        areas: Areas::Both,
        musicbrainz: true,
        cover: true,
        ..Options::default()
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// How the listing shows a finished lookup: the stereo area's release if there is one, else any.
pub fn info_of(key: &str, p: &Prefetched) -> LookupInfo {
    let best = p
        .areas
        .iter()
        .find(|a| a.matched.is_some() && dsdbox_sacd::info::area_name(a.slot) == "stereo")
        .or_else(|| p.areas.iter().find(|a| a.matched.is_some()));
    match best {
        Some(a) => {
            let m = a.matched.as_ref().expect("matched");
            LookupInfo {
                key: key.into(),
                status: LookupStatus::Matched,
                title: m.release.title.clone().unwrap_or_default(),
                artist: credit_name(&m.release.credits),
                year: m.release.date.clone().unwrap_or_default().chars().take(4).collect(),
                cover: a.cover.as_ref().map(|c| format!("data:{};base64,{}", c.mime, base64(&c.data))),
            }
        }
        None => LookupInfo {
            key: key.into(),
            status: if !p.areas.is_empty() && p.areas.iter().all(|a| a.failed) {
                failed_status(dsdbox_sacd::sandbox::network_blocked())
            } else {
                LookupStatus::NoMatch
            },
            title: String::new(),
            artist: String::new(),
            year: String::new(),
            cover: None,
        },
    }
}

/// Why a lookup failed, as the listing shows it.
fn failed_status(network_blocked: bool) -> LookupStatus {
    if network_blocked {
        LookupStatus::NoNetwork
    } else {
        LookupStatus::Failed
    }
}

fn running_info(key: &str) -> LookupInfo {
    LookupInfo {
        key: key.into(),
        status: LookupStatus::Running,
        title: String::new(),
        artist: String::new(),
        year: String::new(),
        cover: None,
    }
}

/// Starts the lookup of a disc on a background thread, unless one is running or finished for it (a failed
/// one is tried again). `emit` is told when it starts and when it ends; a lookup cancelled meanwhile
/// says nothing.
pub fn start(source: Source, emit: impl Fn(LookupInfo) + Send + 'static) {
    let key = source.key();
    let entry;
    {
        let mut c = lock(cache());
        if let Some(old) = c.lookups.get(&key) {
            let info = match &*lock(&old.state) {
                State::Running => Some(running_info(&key)),
                State::Done(p) if info_of(&key, p).status != LookupStatus::Failed => Some(info_of(&key, p)),
                State::Done(_) => None,
            };
            if let Some(i) = info {
                emit(i);
                return;
            }
        }
        entry = Arc::new(Entry {
            state: Mutex::new(State::Running),
            cv: Condvar::new(),
            token: CancelToken::new(),
            listed: c.listed.get(&key).cloned(),
        });
        c.lookups.insert(key.clone(), Arc::clone(&entry));
    }
    emit(running_info(&key));
    let spawned = std::thread::Builder::new().name("mb-lookup".into()).spawn(move || {
        let o = lookup_options();
        let mut on = |_| {};
        let r = match &source {
            Source::Iso(p) => lookup_areas(&IsoSource(p.clone()), &o, &entry.token, &mut on),
            Source::Ps3(h, p) => lookup_areas(&Ps3Source::new(h, *p), &o, &entry.token, &mut on),
        };
        let p = Arc::new(r.unwrap_or_else(|_| {
            // the disc could not be read: nothing was asked, and the copy will say why
            Prefetched::default()
        }));
        let current = lock(cache()).lookups.get(&key).is_some_and(|c| Arc::ptr_eq(c, &entry));
        if entry.token.is_cancelled() || !current {
            return;
        }
        *lock(&entry.state) = State::Done(Arc::clone(&p));
        entry.cv.notify_all();
        emit(info_of(&key, &p));
    });
    if spawned.is_err() {
        // no thread: the copy looks up for itself
        lock(cache()).lookups.clear();
    }
}

/// A listing found this disc under `key`: the lookup of another disc there is dropped, running or finished.
pub fn listed(key: &str, disc: &str) {
    let mut c = lock(cache());
    c.listed.insert(key.into(), disc.into());
    let same = c.lookups.get(key).is_none_or(|e| match &*lock(&e.state) {
        State::Running => e.listed.as_deref() == Some(disc),
        State::Done(p) => p.disc == disc,
    });
    if !same {
        if let Some(e) = c.lookups.remove(key) {
            e.drop_it();
        }
    }
}

/// The disc last listed under `key`.
#[cfg(test)]
pub(crate) fn listed_disc(key: &str) -> Option<String> {
    lock(cache()).listed.get(key).cloned()
}

/// Drops the lookup of a disc (the user turned it off): a running one is ignored when it ends.
pub fn cancel(key: &str) {
    if let Some(e) = lock(cache()).lookups.remove(key) {
        e.drop_it();
    }
}

/// Puts a finished lookup in the cache, as if [`start`] had run (tests: nothing is asked).
#[cfg(test)]
pub(crate) fn put_finished(key: &str, p: Prefetched) {
    let entry = Entry {
        state: Mutex::new(State::Done(Arc::new(p))),
        cv: Condvar::new(),
        token: CancelToken::new(),
        listed: None,
    };
    lock(cache()).lookups.insert(key.into(), Arc::new(entry));
}

/// What a copy gets from the cache.
pub enum Cached {
    /// The lookup finished, with a match or without one.
    Ready(Arc<Prefetched>),
    /// There is none (never started or cancelled): the copy looks up for itself.
    None,
    /// The lookup started at load could not reach the service, or it was busy, after all its retries. Asking
    /// again at copy time would hold the copy up for minutes, so the copy uses the disc's own text.
    Failed,
    /// The app runs in a Flatpak without network access.
    NoNetwork,
    /// It did not end within the deadline.
    TimedOut,
}

/// The finished lookup of a disc. If it still runs, waits for it (`on_wait` is called once first), until
/// `deadline` passes or the job is cancelled.
pub fn wait(key: &str, ctx: &Ctx, deadline: Duration, on_wait: impl FnOnce()) -> Cached {
    let Some(entry) = lock(cache()).lookups.get(key).cloned() else {
        return Cached::None;
    };
    let t0 = Instant::now();
    let mut st = lock(&entry.state);
    let mut said = false;
    let mut on_wait = Some(on_wait);
    loop {
        match &*st {
            State::Done(p) => {
                return match info_of(key, p).status {
                    LookupStatus::Failed => Cached::Failed,
                    LookupStatus::NoNetwork => Cached::NoNetwork,
                    _ if p.areas.is_empty() => Cached::None,
                    _ => Cached::Ready(Arc::clone(p)),
                };
            }
            State::Running => {
                if entry.token.is_cancelled() || ctx.is_cancelled() {
                    return Cached::None;
                }
                if t0.elapsed() >= deadline {
                    return Cached::TimedOut;
                }
                if !said {
                    said = true;
                    if let Some(f) = on_wait.take() {
                        f();
                    }
                }
                st = entry
                    .cv
                    .wait_timeout(st, Duration::from_millis(100))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{base64, failed_status};
    use crate::model::LookupStatus;

    #[test]
    fn a_failed_lookup_says_when_the_sandbox_is_the_reason() {
        assert_eq!(failed_status(false), LookupStatus::Failed);
        assert_eq!(failed_status(true), LookupStatus::NoNetwork);
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
