//! Reads PCM audio files (WAV, FLAC, AIFF, ALAC and the lossy formats) with symphonia, block by block.
//! The vendored `dsd_measure::aiff` is used only inside dsd-measure's own content analysis and goes when that crate is
//! published with a reader we can share.

use super::{Ctx, EngineError};
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SErr;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub(crate) struct Block<'a> {
    pub rate: u32,
    pub channels: usize,
    /// Frames in the file, 0 when it does not say.
    pub total: u64,
    /// Interleaved, full scale 1.0.
    pub samples: &'a [f32],
}

/// Opens a PCM file and reads its header.
pub(crate) fn open(input: &Path) -> Result<Box<dyn FormatReader>, EngineError> {
    let file = std::fs::File::open(input).map_err(EngineError::failed)?;
    let mut hint = Hint::new();
    if let Some(e) = input.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| EngineError::failed(format!("cannot read this audio file: {e}")))
}

/// Hands every decoded block to `each`. Returns how many damaged packets were left out.
pub(crate) fn decode(input: &Path, ctx: &Ctx, mut each: impl FnMut(Block<'_>) -> Result<(), EngineError>) -> Result<u64, EngineError> {
    let mut fmt = open(input)?;
    let track = fmt
        .default_track(TrackType::Audio)
        .ok_or_else(|| EngineError::failed("no audio track in this file"))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| EngineError::failed("no audio track in this file"))?
        .clone();
    let (id, total) = (track.id, track.num_frames.unwrap_or(0));
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| EngineError::failed(format!("this audio format cannot be decoded: {e}")))?;
    let (mut damaged, mut buf) = (0u64, Vec::<f32>::new());
    loop {
        if ctx.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let p = match fmt.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(EngineError::failed(e)),
        };
        if p.track_id != id {
            continue;
        }
        let b = match dec.decode(&p) {
            Ok(b) => b,
            Err(SErr::DecodeError(_)) => {
                damaged += 1;
                continue;
            }
            Err(e) => return Err(EngineError::failed(e)),
        };
        let (channels, rate) = (b.spec().channels().count(), b.spec().rate());
        buf.resize(b.samples_interleaved(), 0.0);
        b.copy_to_slice_interleaved(&mut buf);
        each(Block {
            rate,
            channels,
            total,
            samples: &buf,
        })?;
    }
    Ok(damaged)
}
