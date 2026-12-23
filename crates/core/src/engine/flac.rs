//! FLAC and Ogg FLAC output with libFLAC (the Xiph reference encoder; the unsafe calls live in
//! `libflac.rs`): streaming, with Vorbis comments and the cover picture, no padding, no seektable.
//! The encode wrapper is public so the quality gate (tests/flac_gate.rs) and the fuzz target
//! exercise exactly what Convert uses.

use super::libflac::{Encoder, Params, Picture};
use super::tags::Tags;
use super::EngineError;
use std::fs::OpenOptions;
use std::path::Path;

/// Frames per FLAC block (inside the FLAC subset at every sample rate).
pub const BLOCK_FRAMES: usize = 4096;

/// The container the stream is written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Container {
    /// Native FLAC (`.flac`).
    #[default]
    Flac,
    /// FLAC in an Ogg container (`.oga`).
    Ogg,
}

fn fail(e: impl std::fmt::Display) -> EngineError {
    EngineError::failed(format!("FLAC encoding failed: {e}"))
}

/// Streams PCM into `path`. `next` fills the buffer with interleaved samples (cleared first by
/// the callee) and returns the number of frames, 0 at the end; it may stop the job by returning
/// an error. `total_frames` is the exact length.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    path: &Path,
    container: Container,
    rate: u32,
    bits: u32,
    channels: u8,
    total_frames: u64,
    tags: &Tags,
    mut next: impl FnMut(&mut Vec<i32>) -> Result<usize, EngineError>,
) -> Result<(), EngineError> {
    let mut comments: Vec<(&str, &str)> = Vec::new();
    for (k, v) in [("TITLE", &tags.title), ("ARTIST", &tags.artist), ("ALBUM", &tags.album)] {
        if let Some(v) = v {
            comments.push((k, v));
        }
    }
    let cover = tags.cover.as_ref().map(|(mime, data)| Picture { mime, data });
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(fail)?;
    let params = Params {
        rate,
        bits,
        channels: u32::from(channels),
        total_frames,
        block_frames: BLOCK_FRAMES as u32,
        ogg: container == Container::Ogg,
    };
    let mut enc = Encoder::new(file, &params, &comments, cover).map_err(fail)?;
    let mut buf = Vec::new();
    loop {
        let n = next(&mut buf)?;
        if n == 0 {
            break;
        }
        if buf.len() < n * usize::from(channels) {
            return Err(fail("the block holds fewer samples than frames * channels"));
        }
        enc.write(&buf, n).map_err(fail)?;
    }
    enc.finish().map_err(fail)
}

/// Encodes interleaved samples held in memory (tests, fuzzing, tools).
pub fn encode_pcm(
    path: &Path,
    container: Container,
    rate: u32,
    bits: u32,
    channels: u8,
    samples: &[i32],
    tags: &Tags,
) -> Result<(), EngineError> {
    let frame = usize::from(channels);
    let mut pos = 0;
    encode(path, container, rate, bits, channels, (samples.len() / frame) as u64, tags, |buf| {
        buf.clear();
        let end = (pos + BLOCK_FRAMES * frame).min(samples.len() / frame * frame);
        buf.extend_from_slice(&samples[pos..end]);
        let n = (end - pos) / frame;
        pos = end;
        Ok(n)
    })
}
