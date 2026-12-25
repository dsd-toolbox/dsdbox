//! One track of a disc as a stream of DSD, for listening: the audio that a copy with the default options writes.

use crate::error::{Error, Result};
use crate::extract::track_range;
use crate::source::{open_disc, Image, SbDisc, Want};
use scarletbook::{CursorOptions, FrameSpan, SeekPolicy, SpeculativeOptions, TrackAudioCursor};

/// Bytes per channel in a frame, 1/75 of a second of DSD64.
pub const FRAME_BYTES: usize = 4704;

/// Frames that are damaged or missing hold filler, as in a copy.
pub struct TrackReader {
    disc: SbDisc,
    /// `None` after a failed read: there is nothing to go on from.
    cursor: Option<TrackAudioCursor>,
    channels: u8,
    frames: u32,
}

impl TrackReader {
    /// Track `number` (from 1) of the area `area` names; only the area's table of contents is read here. A track far
    /// into the area starts where a search finds it, as in a copy without `exact`: a network disc would otherwise be
    /// read from the area's start.
    pub fn open(image: &Image, area: Want, number: u32) -> Result<TrackReader> {
        let mut disc = open_disc(image)?;
        let missing = || Error::Disc(format!("the disc has no track {number} in this area"));
        let found = disc.toc().areas.iter().find(|a| area.wants(a.slot)).ok_or_else(missing)?;
        let index = (number as usize)
            .checked_sub(1)
            .filter(|i| *i < found.tracks.len())
            .ok_or_else(missing)?;
        let (slot, channels) = (found.slot, found.channel_count);
        let (first, end) = track_range(found, index, true);
        // refused: the exact start is used
        let _ = disc.set_seek_policy(slot, SeekPolicy::Speculative(SpeculativeOptions::default()));
        let cursor = disc.audio_cursor(slot, FrameSpan::Range(first, end), CursorOptions::new())?;
        Ok(TrackReader {
            disc,
            cursor: Some(cursor),
            channels,
            frames: end - first,
        })
    }

    pub fn channels(&self) -> u8 {
        self.channels
    }

    /// The length of the whole track in frames.
    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Hands the next frames, `count` at most, to `take`: [`FRAME_BYTES`] for each channel, interleaved by byte, the first
    /// bit in time highest. Returns how many there were; 0 is the end of the track.
    pub fn read(&mut self, count: usize, mut take: impl FnMut(&[u8])) -> Result<usize> {
        let cursor = self
            .cursor
            .take()
            .ok_or_else(|| Error::Disc("reading the track has failed before".into()))?;
        let mut audio = self.disc.read_track_audio(cursor);
        let mut got = 0;
        while got < count {
            let Some(frame) = audio.next() else { break };
            take(&frame?.data);
            got += 1;
        }
        self.cursor = Some(audio.into_cursor());
        Ok(got)
    }
}
