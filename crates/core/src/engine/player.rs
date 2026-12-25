//! What plays now: at most one track of a disc, on one thread for all of them. Without the cargo feature `listen` every track fails.

use crate::model::{AreaChoice, PlayState};
use dsdbox_sacd::CancelToken;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

/// Where the track is read from.
#[cfg_attr(not(feature = "listen"), allow(dead_code))] // then nothing reads it
pub enum Disc {
    Iso(PathBuf),
    Ps3(String, u16),
}

/// A track to play, and whom to tell.
struct Order {
    disc: Disc,
    area: AreaChoice,
    track: u32,
    stop: CancelToken,
    tell: Box<dyn Fn(PlayState) + Send>,
}

/// The one thread that uses the audio library; it lives as long as the process. On Windows cpal keeps an object for the
/// whole process that belongs to the thread which used cpal first, so that thread must not end (cpal#1302).
fn audio_thread() -> &'static Sender<Order> {
    static THREAD: OnceLock<Sender<Order>> = OnceLock::new();
    THREAD.get_or_init(|| {
        let (tx, orders) = channel::<Order>();
        std::thread::spawn(move || {
            for order in orders {
                // a panic must not end the thread, not even one of the listener to the news
                let _ = catch_unwind(AssertUnwindSafe(|| order.run()));
            }
        });
        tx
    })
}

impl Order {
    fn run(self) {
        if self.stop.is_cancelled() {
            return;
        }
        let play = || play(&self.disc, self.area, self.track, &self.stop, &self.tell);
        let ended = catch_unwind(AssertUnwindSafe(play));
        let ended = ended.unwrap_or_else(|_| PlayState::Failed("unexpected error while reading the disc".into()));
        if !self.stop.is_cancelled() {
            (self.tell)(ended);
        }
    }
}

/// Holds the stop of the newest track.
#[derive(Default)]
pub struct Player(Mutex<CancelToken>);

impl Player {
    /// Plays a track in place of the one that plays now. Never waits: the track starts when the one before has given back
    /// the audio device, and the one connection a PS3 takes.
    pub fn start(&self, disc: Disc, area: AreaChoice, track: u32, tell: impl Fn(PlayState) + Send + 'static) {
        let mut newest = self.0.lock().unwrap_or_else(|e| e.into_inner());
        newest.cancel();
        *newest = CancelToken::new();
        // the thread never ends, so there is always somebody to take it
        let _ = audio_thread().send(Order {
            disc,
            area,
            track,
            stop: newest.clone(),
            tell: Box::new(tell),
        });
    }

    pub fn stop(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).cancel();
    }
}

#[cfg(feature = "listen")]
fn play(disc: &Disc, area: AreaChoice, track: u32, stop: &CancelToken, tell: &dyn Fn(PlayState)) -> PlayState {
    use super::listen::{default_device, play_track};
    let played = default_device().and_then(|device| play_track(&device, disc.image(stop)?, area, track, stop, tell));
    played.map_or_else(|e| PlayState::Failed(e.to_string()), |()| PlayState::Ended)
}

#[cfg(not(feature = "listen"))]
fn play(_: &Disc, _: AreaChoice, _: u32, _: &CancelToken, _: &dyn Fn(PlayState)) -> PlayState {
    PlayState::Failed("this build of dsdbox cannot play sound".into())
}

#[cfg(feature = "listen")]
impl Disc {
    fn image(&self, stop: &CancelToken) -> Result<dsdbox_sacd::source::Image, super::EngineError> {
        use super::EngineError;
        use std::sync::Arc;
        Ok(match self {
            Disc::Iso(path) => {
                let file = std::fs::File::open(path);
                Arc::new(file.map_err(|e| EngineError::failed(format!("cannot open {}: {e}", path.display())))?)
            }
            Disc::Ps3(host, port) => {
                super::ps3::check_address(host, *port).map_err(EngineError::Failed)?;
                Arc::new(dsdbox_sacd::source::RemoteImage::connect(host, *port, stop).map_err(EngineError::failed)?)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A file that is not there fails in every build, with or without sound.
    #[test]
    fn a_track_that_cannot_be_played_says_so_once() {
        let (player, (tx, rx)) = (Player::default(), channel());
        player.start(Disc::Iso("/no/such.iso".into()), AreaChoice::Stereo, 1, move |s| {
            tx.send(s).unwrap()
        });
        assert!(matches!(rx.recv_timeout(Duration::from_secs(60)), Ok(PlayState::Failed(_))));
        assert!(rx.recv_timeout(Duration::from_secs(60)).is_err(), "no more news");
    }

    #[test]
    fn a_track_that_was_replaced_or_stopped_is_silent() {
        let (player, (tx, rx)) = (Player::default(), channel());
        let hold = std::sync::Arc::new(Mutex::new(()));
        let held = hold.lock().unwrap();
        // the first one hangs in its news, so the others wait behind it
        let (gate, first) = (hold.clone(), tx.clone());
        player.start(Disc::Iso("/no/1.iso".into()), AreaChoice::Stereo, 1, move |_| {
            first.send(1).unwrap();
            drop(gate.lock());
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(60)), Ok(1));
        let second = tx.clone();
        player.start(Disc::Iso("/no/2.iso".into()), AreaChoice::Stereo, 1, move |_| {
            second.send(2).unwrap()
        });
        player.start(Disc::Iso("/no/3.iso".into()), AreaChoice::Stereo, 1, move |_| tx.send(3).unwrap());
        player.stop();
        drop(held);
        assert!(rx.recv_timeout(Duration::from_secs(60)).is_err(), "all have ended, without news");
    }

    /// Also when the news go to somebody who panics.
    #[test]
    fn every_track_uses_the_same_thread() {
        let (tx, rx) = channel();
        for number in 0..3 {
            let tx = tx.clone();
            // each started by a thread that ends, on a player of its own
            let starter = std::thread::spawn(move || {
                Player::default().start(Disc::Iso("/no/such.iso".into()), AreaChoice::Stereo, 1, move |_| {
                    tx.send(std::thread::current().id()).unwrap();
                    assert!(number != 0, "this panic is part of the test");
                });
            });
            starter.join().unwrap();
        }
        let ids: Vec<_> = (0..3).map(|_| rx.recv_timeout(Duration::from_secs(60)).unwrap()).collect();
        assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    }
}
