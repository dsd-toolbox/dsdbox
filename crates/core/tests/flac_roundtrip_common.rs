//! Shared by tests/flac_gate.rs and the cargo-fuzz target (fuzz/fuzz_targets/flac_roundtrip.rs):
//! encode with the app's FLAC wrapper, decode with an independent decoder (symphonia), and require the
//! samples to match bit for bit.
//!
//! The harness does not care which encoder is behind `encode_under_test`: that one function is the only
//! place that names the encoder, so another encoder (for example a pure-Rust one) is re-checked against
//! exactly the same corpus, oracle and fuzz property by changing it alone.

#![allow(dead_code)]

use dsdbox_core::engine::flac::{encode_pcm, Container};
use dsdbox_core::Tags;
use std::path::Path;

/// Encodes `samples` (interleaved) to `path`; `ogg` selects Ogg FLAC instead of native FLAC.
pub fn encode_under_test(path: &Path, ogg: bool, rate: u32, bits: u32, ch: u8, samples: &[i32]) -> Result<(), String> {
    let c = if ogg { Container::Ogg } else { Container::Flac };
    encode_pcm(path, c, rate, bits, ch, samples, &Tags::default()).map_err(|e| format!("encode: {e:?}"))
}

pub const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 352_800];

/// Decodes with symphonia (an independent, complete FLAC decoder: claxon cannot read the escape-coded
/// Rice partitions that an impulse produces). Returns bits per sample and the interleaved samples.
pub fn decode(path: &Path) -> Result<(u32, u32, usize, Vec<i32>), String> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    let e = |x: &dyn std::fmt::Display| format!("decode: {x}");
    let mss = MediaSourceStream::new(Box::new(std::fs::File::open(path).map_err(|x| e(&x))?), Default::default());
    let mut fmt = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|x| e(&x))?;
    let t = fmt.default_track(TrackType::Audio).ok_or("no track")?;
    let p = t.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio")?.clone();
    let (id, bits) = (t.id, p.bits_per_sample.ok_or("no bits")?);
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&p, &AudioDecoderOptions::default())
        .map_err(|x| e(&x))?;
    let (mut out, mut rate, mut ch) = (Vec::new(), 0, 0);
    while let Some(pk) = fmt.next_packet().map_err(|x| e(&x))? {
        if pk.track_id != id {
            continue;
        }
        let b = dec.decode(&pk).map_err(|x| e(&x))?;
        rate = b.spec().rate();
        ch = b.spec().channels().count();
        let mut v = vec![0f64; b.samples_interleaved()];
        b.copy_to_slice_interleaved(&mut v);
        let sc = (1u64 << (bits - 1)) as f64;
        out.extend(v.iter().map(|x| (x * sc).round() as i32));
    }
    Ok((bits, rate, ch, out))
}

/// Decodes with the reference decoder (`flac -d`), the authority on what a stream holds. None when the `flac`
/// command is not installed.
pub fn decode_reference(path: &Path, bits: u32) -> Option<Result<Vec<i32>, String>> {
    let o = std::process::Command::new("flac")
        .args(["-d", "-s", "-c", "--force-raw-format", "--endian=little", "--sign=signed"])
        .arg(path)
        .output()
        .ok()?;
    if !o.status.success() {
        return Some(Err(format!("flac -d failed: {}", String::from_utf8_lossy(&o.stderr))));
    }
    let w = (bits / 8) as usize;
    Some(Ok(o
        .stdout
        .chunks_exact(w)
        .map(|c| {
            if w == 2 {
                i32::from(i16::from_le_bytes([c[0], c[1]]))
            } else {
                i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8
            }
        })
        .collect()))
}

fn same(got: &[i32], samples: &[i32], who: &str) -> Result<(), String> {
    if got != samples {
        let i = got.iter().zip(samples).position(|(a, b)| a != b);
        return Err(format!(
            "{who}: samples differ (len {} vs {}, first at {:?})",
            got.len(),
            samples.len(),
            i
        ));
    }
    Ok(())
}

pub fn roundtrip(path: &Path, rate: u32, bits: u32, ch: u8, samples: &[i32]) -> Result<(), String> {
    roundtrip_in(path, false, rate, bits, ch, samples)
}

/// Encode, then require both decoders to return the input: symphonia (what dsdbox itself reads with) and `flac -d`.
pub fn roundtrip_in(path: &Path, ogg: bool, rate: u32, bits: u32, ch: u8, samples: &[i32]) -> Result<(), String> {
    encode_under_test(path, ogg, rate, bits, ch, samples)?;
    let (b, r, c, got) = decode(path)?;
    if (r, b, c) != (rate, bits, usize::from(ch)) {
        return Err(format!("stream parameters {:?}", (r, b, c)));
    }
    same(&got, samples, "symphonia")?;
    if let Some(reference) = decode_reference(path, bits) {
        same(&reference?, samples, "flac -d")?;
    }
    Ok(())
}

/// Sample rate, bits per sample and channels from STREAMINFO, at its fixed place in the first bytes of a FLAC or an Ogg
/// FLAC file. `flac -d` itself refuses a stream whose frame headers disagree with STREAMINFO.
fn stream_params(path: &Path) -> Result<(u32, u32, usize), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read: {e}"))?;
    // Ogg FLAC: a page header with one lacing value (28 bytes), then 0x7F "FLAC", the version and the header count.
    let start = if bytes.starts_with(b"OggS") { 28 + 9 } else { 0 };
    let head = bytes.get(start..start + 42).ok_or("no STREAMINFO")?;
    if !head.starts_with(b"fLaC") || head[4] & 0x7F != 0 {
        return Err("no STREAMINFO".into());
    }
    // "fLaC", a block header of 4 bytes, 10 bytes of block and frame sizes, then rate:20, channels-1:3, bits-1:5.
    let v = u32::from_be_bytes([head[18], head[19], head[20], head[21]]);
    Ok((v >> 12, ((v >> 4) & 0x1F) + 1, ((v >> 9) & 7) as usize + 1))
}

pub static OVERRULED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Encode, then `check`. This is the fuzz oracle.
pub fn roundtrip_reference(path: &Path, ogg: bool, rate: u32, bits: u32, ch: u8, samples: &[i32]) -> Result<(), String> {
    encode_under_test(path, ogg, rate, bits, ch, samples)?;
    check(path, rate, bits, ch, samples)
}

/// Does the file at `path` hold these samples with these parameters? The reference decoder decides on the samples
/// (symphonia if `flac` is not installed): symphonia 0.6.1 loses sync in a stream whose verbatim frame holds many
/// look-alike frame headers (issue 110), which is the decoder's limit, not the encoder's, so random input must not be
/// judged by it. The stream parameters must be right in every case (issue 130: raw samples alone do not show a wrong
/// rate or channel count).
pub fn check(path: &Path, rate: u32, bits: u32, ch: u8, samples: &[i32]) -> Result<(), String> {
    let want = (rate, bits, usize::from(ch));
    let params = stream_params(path)?;
    if params != want {
        return Err(format!("STREAMINFO holds {params:?}, not {want:?}"));
    }
    let symphonia = decode(path).and_then(|(b, r, c, got)| {
        if (r, b, c) != want {
            return Err(format!("stream parameters {:?}", (r, b, c)));
        }
        same(&got, samples, "symphonia")
    });
    let Some(reference) = decode_reference(path, bits) else {
        return symphonia;
    };
    same(&reference?, samples, "flac -d")?;
    if let Err(e) = symphonia {
        // Counted and printed so that a rise is noticed: each line is a stream libFLAC reads right and symphonia does not.
        let n = OVERRULED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        eprintln!("libFLAC overruled symphonia ({e}); {n} so far in this process");
    }
    Ok(())
}

/// The fuzz and smoke-test entry: parameters and samples from raw bytes.
pub fn from_bytes(data: &[u8], dir: &Path) {
    if data.len() < 4 {
        return;
    }
    let rate = RATES[usize::from(data[0] & 0x7F) % RATES.len()];
    let bits = [16u32, 24][usize::from(data[1]) % 2];
    let ch = [1u8, 2, 6][usize::from(data[2]) % 3];
    let body = &data[3..];
    let per = if bits == 16 { 2 } else { 3 };
    let n = body.len() / per / usize::from(ch) * usize::from(ch);
    if n == 0 {
        return;
    }
    let samples: Vec<i32> = body
        .chunks_exact(per)
        .take(n)
        .map(|c| {
            if per == 2 {
                i32::from(i16::from_le_bytes([c[0], c[1]]))
            } else {
                i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8
            }
        })
        .collect();
    let ogg = data[0] & 0x80 != 0;
    let path = dir.join(if ogg { "f.oga" } else { "f.flac" });
    let _ = std::fs::remove_file(&path);
    if let Err(e) = roundtrip_reference(&path, ogg, rate, bits, ch, &samples) {
        panic!(
            "{} round trip failed at {rate} Hz {bits}-bit {ch} ch, {} frames: {e}",
            if ogg { "Ogg FLAC" } else { "FLAC" },
            samples.len() / usize::from(ch)
        );
    }
}
