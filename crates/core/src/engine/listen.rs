//! Listening (cargo feature `listen`, off by default): plays DSD as PCM on an audio device through `cpal`.
//!
//! The samples are the ones Convert writes to a 24-bit WAV with the same settings: the same `dsd2pcm` conversion runs on
//! a worker thread, into a ring that the device's callback empties. Nothing here resamples, mixes or dithers. What the
//! system's own mixer does behind the device is outside our reach.

use super::convert::{pcm_options, RATES};
use super::EngineError;
use crate::model::{AreaChoice, LowPass, PlayState};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, SampleFormat, SizedSample, StreamConfig, SupportedStreamConfigRange};
use dsd2pcm::convert::{check_options, dsd64_to_pcm_with};
use dsd2pcm::decimator::output_len;
use dsd2pcm::io::{DsdInfo, DsdRead};
use dsd2pcm::wav::{header_len, WavFormat, WavWriter};
use dsd2pcm::{open_input, Input, PcmOptions, PcmRate, Threads};
use dsdbox_sacd::source::Image;
use dsdbox_sacd::track::{TrackReader, FRAME_BYTES};
use dsdbox_sacd::{CancelToken, Want};
use std::io::{Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// DSD to play: a file ([`open`]) or any other `dsd2pcm` reader.
pub type Source = Box<dyn DsdRead + Send>;

/// How to play; the fields mean the same as in `ConvertSpec`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ListenOptions {
    /// 88200, 176400 or 352800; `None` takes the lowest of them that the device plays.
    pub rate_hz: Option<u32>,
    pub low_pass: LowPass,
    pub gain_db: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ListenState {
    Playing,
    Paused,
    /// The whole track was played.
    Ended,
    /// The device or the conversion failed; the text says why.
    Failed(String),
}

/// How far playback is. `frames` counts what the device has taken, so it is ahead of the ear by the device's own buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub frames: u64,
    pub total_frames: u64,
    pub rate_hz: u32,
}

impl Position {
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate_hz)
    }
    pub fn total_seconds(&self) -> f64 {
        self.total_frames as f64 / f64::from(self.rate_hz)
    }
}

/// Opens a DSF or DFF file for [`Listener::start_on`].
pub fn open(path: &Path) -> Result<Source, EngineError> {
    match open_input(path).map_err(EngineError::failed)? {
        Input::Dsd(r) => Ok(r),
        Input::Pcm(_) => Err(EngineError::failed("input is PCM, not DSD")),
    }
}

/// A track of a disc, as a copy writes it.
struct DiscTrack(TrackReader);

impl DsdRead for DiscTrack {
    fn info(&self) -> DsdInfo {
        let samples = u64::from(self.0.frames()) * FRAME_BYTES as u64 * 8;
        DsdInfo::new(u16::from(self.0.channels()), 64 * 44_100, samples)
    }
    fn read_bytes(&mut self, max_bytes: usize, out: &mut [Vec<u8>]) -> dsd2pcm::Result<usize> {
        let count = (max_bytes / FRAME_BYTES).max(1);
        let channels = usize::from(self.0.channels());
        let read = self.0.read(count, |frame| {
            for (c, channel) in out.iter_mut().enumerate() {
                channel.extend(frame.iter().skip(c).step_by(channels));
            }
        });
        read.map(|frames| frames * FRAME_BYTES)
            .map_err(|e| std::io::Error::other(e.to_string()).into())
    }
}

/// Opens a track of a disc for [`Listener::start_on`]. `area` is one area, not both.
pub fn open_track(image: &Image, area: AreaChoice, track: u32) -> Result<Source, EngineError> {
    let area = match area {
        AreaChoice::Stereo => Want::Stereo,
        AreaChoice::Multichannel => Want::Multichannel,
        AreaChoice::Both => return Err(EngineError::failed("a track is in one area")),
    };
    Ok(Box::new(DiscTrack(
        TrackReader::open(image, area, track).map_err(EngineError::failed)?,
    )))
}

/// The system's default output.
pub fn default_device() -> Result<cpal::Device, EngineError> {
    let device = cpal::default_host().default_output_device();
    device.ok_or_else(|| EngineError::failed("there is no audio output device"))
}

/// Plays a track of a disc to its end, or until `stop`; `tell` hears when it has started.
pub fn play_track(
    device: &impl DeviceTrait,
    image: Image,
    area: AreaChoice,
    track: u32,
    stop: &CancelToken,
    tell: &dyn Fn(PlayState),
) -> Result<(), EngineError> {
    let listener = Listener::start_on(device, open_track(&image, area, track)?, &ListenOptions::default())?;
    tell(PlayState::Playing);
    while !stop.is_cancelled() {
        match listener.state() {
            ListenState::Playing | ListenState::Paused => std::thread::sleep(Duration::from_millis(50)),
            ListenState::Ended => break,
            ListenState::Failed(e) => return Err(EngineError::Failed(e)),
        }
    }
    Ok(())
}

/// One track being played. Dropping it stops the sound and ends its thread.
pub struct Listener<S = cpal::Stream> {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    stream: S,
    channels: u64,
    total_frames: u64,
    rate_hz: u32,
}

impl Listener {
    /// Plays a DSF or DFF file on the system's default output. For one thread that lives as long as the process only:
    /// see `engine::player`.
    pub fn start(path: &Path, opts: &ListenOptions) -> Result<Listener, EngineError> {
        let source = open(path)?;
        Listener::start_on(&default_device()?, source, opts)
    }
}

impl<S: StreamTrait> Listener<S> {
    /// Plays `source` on `device`.
    pub fn start_on<D: DeviceTrait<Stream = S>>(device: &D, source: Source, opts: &ListenOptions) -> Result<Self, EngineError> {
        let info = source.info();
        let channels = info.channels;
        // cpal does not say which speaker a channel is, and the order differs between systems.
        if !(1..=2).contains(&channels) {
            return Err(EngineError::failed(format!(
                "listening plays mono and stereo only; this track has {channels} channels"
            )));
        }
        let wanted = match &opts.rate_hz {
            Some(hz) => std::slice::from_ref(hz),
            None => &RATES[..],
        };
        let mut plans = Vec::new();
        let mut refused = None;
        for &hz in wanted {
            let rate = PcmRate::from_hz(hz)
                .ok_or_else(|| EngineError::failed(format!("unsupported PCM rate {hz} Hz (use 88200, 176400 or 352800)")))?;
            // one thread is many times faster than real time
            let pcm = pcm_options(rate, opts.low_pass, opts.gain_db)?.with_threads(Threads::Single);
            match check_options(&pcm) {
                Ok(()) => plans.push(pcm),
                Err(e) => refused = Some(e), // the wide filter does not exist at 88.2 kHz
            }
        }
        if let (true, Some(e)) = (plans.is_empty(), refused) {
            return Err(EngineError::failed(e));
        }
        let ranges: Vec<_> = device.supported_output_configs().map_err(device_error)?.collect();
        let (pcm, config, format) = plans
            .into_iter()
            .find_map(|p| pick(&ranges, channels, p.rate.hz()).map(|(c, f)| (p, c, f)))
            .ok_or_else(|| {
                let rates: Vec<String> = wanted.iter().map(u32::to_string).collect();
                EngineError::failed(format!("the audio device does not play {} Hz", rates.join(", ")))
            })?;
        let rate_hz = pcm.rate.hz();
        let total_frames = output_len(info.samples, pcm.rate);
        // The conversion writes through dsd2pcm's WAV writer, which stops at 4 GiB: say so now, not after half an hour.
        if total_frames * u64::from(channels) * 3 + header_len(WavFormat::I24, channels) > u64::from(u32::MAX) {
            return Err(EngineError::failed(format!("this track is too long to play at {rate_hz} Hz")));
        }

        let shared = Arc::new(Shared::new(rate_hz as usize * usize::from(channels))); // one second
        let stream = match format {
            SampleFormat::I32 => build(device, config, &shared, channels, |v| v << 8),
            _ => build(device, config, &shared, channels, |v| v as f32 / 8_388_608.0),
        }
        .map_err(device_error)?;
        let worker = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("listen".into())
                .spawn(move || {
                    // without this a reader that panics on a damaged disc leaves silence that never ends
                    if catch_unwind(AssertUnwindSafe(|| feed(source, &pcm, &shared))).is_err() {
                        shared.fail("unexpected error while reading the track".into());
                    }
                })
                .map_err(EngineError::failed)?
        };
        let listener = Listener {
            shared,
            worker: Some(worker),
            stream,
            channels: u64::from(channels),
            total_frames,
            rate_hz,
        };
        listener.stream.play().map_err(device_error)?;
        Ok(listener)
    }

    /// Silence, from the next block the device asks for. The device stays open: not every backend can pause a stream.
    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::Relaxed);
    }

    /// Goes on after [`Listener::pause`], at the sample it stopped at.
    pub fn play(&self) {
        self.shared.paused.store(false, Ordering::Relaxed);
    }

    /// Ends playback and closes the device, as dropping the listener does.
    pub fn stop(self) {}

    pub fn position(&self) -> Position {
        Position {
            frames: self.shared.read.load(Ordering::Relaxed) / self.channels,
            total_frames: self.total_frames,
            rate_hz: self.rate_hz,
        }
    }

    pub fn state(&self) -> ListenState {
        if let Some(e) = self.shared.error().clone() {
            ListenState::Failed(e)
        } else if self.shared.ended.load(Ordering::Relaxed) {
            ListenState::Ended
        } else if self.shared.paused.load(Ordering::Relaxed) {
            ListenState::Paused
        } else {
            ListenState::Playing
        }
    }

    /// How often the device ran out of samples: each one is an audible gap.
    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }
}

impl<S> Drop for Listener<S> {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn device_error(e: cpal::Error) -> EngineError {
    EngineError::failed(format!("audio device: {e}"))
}

/// A device setting for `rate` that holds 24-bit samples exactly (32-bit integer or float), with the fewest channels that
/// are enough.
fn pick(ranges: &[SupportedStreamConfigRange], channels: u16, rate: u32) -> Option<(StreamConfig, SampleFormat)> {
    [SampleFormat::I32, SampleFormat::F32].into_iter().find_map(|format| {
        let n = ranges
            .iter()
            .filter(|r| r.sample_format() == format && r.contains_rate(rate) && r.channels() >= channels)
            .map(|r| r.channels())
            .min()?;
        let config = StreamConfig {
            channels: n,
            sample_rate: rate,
            buffer_size: BufferSize::Default,
        };
        Some((config, format))
    })
}

fn build<D: DeviceTrait, T: SizedSample + Send + 'static>(
    device: &D,
    config: StreamConfig,
    shared: &Arc<Shared>,
    channels: u16,
    convert: fn(i32) -> T,
) -> Result<D::Stream, cpal::Error> {
    let (sound, errors) = (shared.clone(), shared.clone());
    let (from, to) = (usize::from(channels), usize::from(config.channels));
    let tail = u64::from(config.sample_rate / 4);
    let mut silent = 0;
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            silent += sound.fill(out, from, to, convert);
            // The device still holds the last samples when it asks for more: wait a little before calling it the end.
            if silent >= tail {
                sound.ended.store(true, Ordering::Relaxed);
            }
        },
        move |e: cpal::Error| match e.kind() {
            ErrorKind::Xrun => {
                errors.underruns.fetch_add(1, Ordering::Relaxed);
            }
            // the sound goes on
            ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
            _ => errors.fail(format!("audio device: {e}")),
        },
        None,
    )
}

/// What the converting thread, the device's callback and the [`Listener`] share. The ring has one writer (the thread) and
/// one reader (the callback); the callback takes no lock and allocates nothing.
struct Shared {
    ring: Box<[AtomicI32]>,
    /// Samples (not frames) put into and taken from the ring since the start.
    written: AtomicU64,
    read: AtomicU64,
    /// Everything is in the ring.
    fed: AtomicBool,
    paused: AtomicBool,
    stop: AtomicBool,
    ended: AtomicBool,
    underruns: AtomicU64,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn new(samples: usize) -> Shared {
        Shared {
            ring: (0..samples).map(|_| AtomicI32::new(0)).collect(),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            fed: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            error: Mutex::new(None),
        }
    }

    fn error(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.error.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps the first failure: later ones follow from it.
    fn fail(&self, text: String) {
        self.error().get_or_insert(text);
    }

    fn slot(&self, at: u64) -> &AtomicI32 {
        &self.ring[(at % self.ring.len() as u64) as usize]
    }

    /// Puts samples into the ring, waiting for room. `false` when playback was stopped.
    fn push(&self, samples: impl Iterator<Item = i32>) -> bool {
        let mut at = self.written.load(Ordering::Relaxed);
        for v in samples {
            while at - self.read.load(Ordering::Acquire) == self.ring.len() as u64 {
                self.written.store(at, Ordering::Release);
                if self.stop.load(Ordering::Relaxed) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            self.slot(at).store(v, Ordering::Relaxed);
            at += 1;
        }
        self.written.store(at, Ordering::Release);
        !self.stop.load(Ordering::Relaxed)
    }

    /// Fills the device's buffer (`to` channels) from the ring (`from` channels), with silence where there is nothing.
    /// Returns the frames of silence that follow the end of the track.
    fn fill<T: Copy>(&self, out: &mut [T], from: usize, to: usize, convert: fn(i32) -> T) -> u64 {
        let silence = convert(0);
        if self.paused.load(Ordering::Relaxed) || self.stop.load(Ordering::Relaxed) {
            out.fill(silence);
            return 0;
        }
        let fed = self.fed.load(Ordering::Acquire); // before `written`, which is final once this is set
        let mut at = self.read.load(Ordering::Relaxed);
        let have = (self.written.load(Ordering::Acquire) - at) as usize / from;
        let want = out.len() / to;
        let (sound, rest) = out.split_at_mut(have.min(want) * to);
        for frame in sound.chunks_exact_mut(to) {
            for (c, s) in frame.iter_mut().enumerate() {
                // mono plays on both front speakers; speakers beyond the track's channels stay silent
                let c = if from == 1 && c == 1 { 0 } else { c };
                *s = if c < from {
                    convert(self.slot(at + c as u64).load(Ordering::Relaxed))
                } else {
                    silence
                };
            }
            at += from as u64;
        }
        rest.fill(silence);
        self.read.store(at, Ordering::Release);
        let missing = want.saturating_sub(have) as u64;
        if fed {
            return missing;
        }
        // The first samples take a moment to come; that is a late start, not a gap.
        if missing > 0 && at > 0 {
            self.underruns.fetch_add(1, Ordering::Relaxed);
        }
        0
    }
}

/// Converts the whole track into the ring.
fn feed(source: Source, pcm: &PcmOptions, shared: &Shared) {
    let channels = source.info().channels;
    let sink = Sink {
        shared,
        header: header_len(WavFormat::I24, channels) as usize,
    };
    let done = WavWriter::new(sink, WavFormat::I24, channels, pcm.rate.hz()).and_then(|mut w| {
        dsd64_to_pcm_with(source, &mut w, pcm, &mut |_| match shared.stop.load(Ordering::Relaxed) {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        })
    });
    match done {
        Ok(_) => shared.fed.store(true, Ordering::Release),
        Err(_) if shared.stop.load(Ordering::Relaxed) => {}
        Err(e) => shared.fail(e.to_string()),
    }
}

/// Takes the WAV file that `dsd2pcm` writes, drops its header and puts the samples into the ring. The file is never
/// finished, so nothing seeks.
struct Sink<'a> {
    shared: &'a Shared,
    /// Header bytes still to come.
    header: usize,
}

impl Write for Sink<'_> {
    /// Takes all of `buf`, which `dsd2pcm` hands over in whole samples.
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let (head, samples) = buf.split_at(self.header.min(buf.len()));
        self.header -= head.len();
        let samples = samples
            .as_chunks::<3>()
            .0
            .iter()
            .map(|b| i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8);
        match self.shared.push(samples) {
            true => Ok(buf.len()),
            false => Err(std::io::Error::other("stopped")),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for Sink<'_> {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}
