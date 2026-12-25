//! What plays now: at most one track of a disc, on a thread of its own. Without the cargo feature `listen` every track fails.

use crate::model::{AreaChoice, PlayState};
use dsdbox_sacd::CancelToken;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread::JoinHandle;

/// Where the track is read from.
#[cfg_attr(not(feature = "listen"), allow(dead_code))] // then nothing reads it
pub enum Disc {
    Iso(PathBuf),
    Ps3(String, u16),
}

#[derive(Default)]
pub struct Player(Mutex<Option<(CancelToken, JoinHandle<()>)>>);

impl Player {
    /// Plays a track in place of the one that plays now. Never waits.
    pub fn start(&self, disc: Disc, area: AreaChoice, track: u32, tell: impl Fn(PlayState) + Send + 'static) {
        let mut now = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let before = now.take();
        if let Some((stop, _)) = &before {
            stop.cancel();
        }
        let stop = CancelToken::new();
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            // it gives the audio device back, and the one connection a PS3 takes
            if let Some((_, thread)) = before {
                let _ = thread.join();
            }
            if stopped.is_cancelled() {
                return;
            }
            let ended = catch_unwind(AssertUnwindSafe(|| play(&disc, area, track, &stopped, &tell)));
            let ended = ended.unwrap_or_else(|_| PlayState::Failed("unexpected error while reading the disc".into()));
            if !stopped.is_cancelled() {
                tell(ended);
            }
        });
        *now = Some((stop, thread));
    }

    pub fn stop(&self) {
        // the thread stays, for the next track to wait for
        if let Some((stop, _)) = &*self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            stop.cancel();
        }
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
    use std::sync::mpsc::channel;
    use std::time::Duration;

    /// A file that is not there fails in every build, with or without sound.
    #[test]
    fn a_track_that_cannot_be_played_says_so_once() {
        let (player, (tx, rx)) = (Player::default(), channel());
        player.start(Disc::Iso("/no/such.iso".into()), AreaChoice::Stereo, 1, move |s| {
            tx.send(s).unwrap()
        });
        assert!(matches!(rx.recv_timeout(Duration::from_secs(60)), Ok(PlayState::Failed(_))));
        assert!(rx.recv_timeout(Duration::from_secs(60)).is_err(), "the thread has ended");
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
}
