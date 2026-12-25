//! Listening, on a device made here in place of a sound card: the test asks for blocks as a card would.
#![cfg(feature = "listen")]

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::*;
use dsdbox_core::engine::listen::{open, open_track, play_track, ListenOptions, ListenState, Listener};
use dsdbox_core::engine::{convert, Ctx, EngineError};
use dsdbox_core::{AreaChoice, ConvertSpec, LowPass, PcmFormat, PlayState};
use dsdbox_sacd::source::Image;
use dsdbox_sacd::{CancelToken, IsoSource, Options};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Play = Box<dyn FnMut(&mut Data, &OutputCallbackInfo) + Send>;
type Report = Box<dyn FnMut(Error) + Send>;

/// The running stream: what it was opened with, and the player's callbacks.
struct Line {
    config: StreamConfig,
    format: SampleFormat,
    play: Play,
    report: Report,
    started: bool,
}

/// A device with the given channels, rates and sample format.
#[derive(Clone)]
struct Card {
    ranges: Vec<SupportedStreamConfigRange>,
    line: Arc<Mutex<Option<Line>>>,
}

struct CardStream(Arc<Mutex<Option<Line>>>);

impl Card {
    fn new(channels: u16, rates: (u32, u32), format: SampleFormat) -> Card {
        let range = SupportedStreamConfigRange::new(channels, rates.0, rates.1, SupportedBufferSize::Unknown, format);
        Card {
            ranges: vec![range],
            line: Arc::default(),
        }
    }
    fn config(&self) -> StreamConfig {
        self.line.lock().unwrap().as_ref().expect("an open stream").config
    }
    /// Asks the player for `frames` frames, as 24-bit samples. Fails when a sample is not exactly 24-bit.
    fn pull(&self, frames: usize) -> Vec<i32> {
        self.try_pull(frames).expect("an open stream")
    }
    /// `None` when the player has closed the stream.
    fn try_pull(&self, frames: usize) -> Option<Vec<i32>> {
        let mut line = self.line.lock().unwrap();
        let line = line.as_mut()?;
        assert!(line.started);
        let n = frames * usize::from(line.config.channels);
        let now = OutputStreamTimestamp {
            callback: StreamInstant::ZERO,
            playback: StreamInstant::ZERO,
        };
        let info = OutputCallbackInfo::new(now);
        Some(match line.format {
            SampleFormat::I32 => {
                let mut b = vec![-1i32; n];
                // SAFETY: the pointer, length and format are those of `b`, which outlives `data`.
                let mut data = unsafe { Data::from_parts(b.as_mut_ptr().cast(), n, line.format) };
                (line.play)(&mut data, &info);
                b.iter().for_each(|v| assert_eq!(v & 0xff, 0));
                b.iter().map(|v| v >> 8).collect()
            }
            SampleFormat::F32 => {
                let mut b = vec![9f32; n];
                // SAFETY: as above.
                let mut data = unsafe { Data::from_parts(b.as_mut_ptr().cast(), n, line.format) };
                (line.play)(&mut data, &info);
                let scaled = b.iter().map(|v| f64::from(*v) * 8_388_608.0);
                scaled.inspect(|v| assert_eq!(v.fract(), 0.0)).map(|v| v as i32).collect()
            }
            f => panic!("opened with {f:?}"),
        })
    }
    fn report(&self, kind: ErrorKind) {
        (self.line.lock().unwrap().as_mut().unwrap().report)(Error::new(kind));
    }
}

impl StreamTrait for CardStream {
    fn play(&self) -> Result<(), Error> {
        self.0.lock().unwrap().as_mut().unwrap().started = true;
        Ok(())
    }
    fn pause(&self) -> Result<(), Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn buffer_size(&self) -> Result<FrameCount, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn now(&self) -> StreamInstant {
        StreamInstant::ZERO
    }
}
impl Drop for CardStream {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

impl PartialEq for Card {
    fn eq(&self, other: &Card) -> bool {
        Arc::ptr_eq(&self.line, &other.line)
    }
}
impl Eq for Card {}
impl std::hash::Hash for Card {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.line).hash(h);
    }
}
impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Card")
    }
}
impl std::fmt::Display for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Card")
    }
}

impl DeviceTrait for Card {
    type SupportedInputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type Stream = CardStream;

    fn description(&self) -> Result<DeviceDescription, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn id(&self) -> Result<DeviceId, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(vec![].into_iter())
    }
    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(self.ranges.clone().into_iter())
    }
    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn build_input_stream_raw<D, E>(&self, _: StreamConfig, _: SampleFormat, _: D, _: E, _: Option<Duration>) -> Result<CardStream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        Err(Error::new(ErrorKind::UnsupportedOperation))
    }
    fn build_output_stream_raw<D, E>(
        &self,
        config: StreamConfig,
        format: SampleFormat,
        play: D,
        report: E,
        _: Option<Duration>,
    ) -> Result<CardStream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        *self.line.lock().unwrap() = Some(Line {
            config,
            format,
            play: Box::new(play),
            report: Box::new(report),
            started: false,
        });
        Ok(CardStream(self.line.clone()))
    }
}

fn track() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/test-stereo-dsd64-1khz.dsf")
}

fn start(card: &Card, opts: &ListenOptions) -> Result<Listener<CardStream>, String> {
    Listener::start_on(card, open(&track()).unwrap(), opts).map_err(|e| e.to_string())
}

/// The interleaved samples of the 24-bit WAV that Convert makes of the track.
fn converted(opts: &ListenOptions, rate_hz: u32) -> Vec<i32> {
    converted_file(track(), opts, rate_hz)
}

fn converted_file(input: PathBuf, opts: &ListenOptions, rate_hz: u32) -> Vec<i32> {
    let dir = tempfile::tempdir().unwrap();
    let spec = ConvertSpec {
        existing: Default::default(),
        input,
        out_dir: dir.path().into(),
        rate_hz,
        format: PcmFormat::Wav,
        bits: 24,
        low_pass: opts.low_pass,
        gain_db: opts.gain_db,
    };
    let out = convert::run(&spec, &Ctx::detached().0).unwrap();
    let wav = std::fs::read(&out.outputs[0]).unwrap();
    let data = dsd2pcm::wav::header_len(dsd2pcm::wav::WavFormat::I24, 2) as usize;
    assert_eq!(&wav[data - 8..data - 4], b"data");
    let len = u32::from_le_bytes(wav[data - 4..data].try_into().unwrap()) as usize;
    let samples = wav[data..data + len].as_chunks::<3>().0;
    samples.iter().map(|b| i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8).collect()
}

/// Pulls blocks until the player says it ended. Blocks that came before the converter are left out.
fn play_out(card: &Card, l: &Listener<CardStream>) -> Vec<i32> {
    let (mut heard, limit) = (Vec::new(), Instant::now() + Duration::from_secs(60));
    while l.state() == ListenState::Playing {
        assert!(Instant::now() < limit, "still playing at {:?}", l.position());
        let before = l.position().frames;
        let block = card.pull(441);
        let new = (l.position().frames - before) as usize * usize::from(card.config().channels);
        assert!(block[new..].iter().all(|&v| v == 0), "silence after the samples");
        heard.extend_from_slice(&block[..new]);
        if new == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(l.state(), ListenState::Ended);
    heard
}

fn wait_for_sound(card: &Card, l: &Listener<CardStream>) {
    let limit = Instant::now() + Duration::from_secs(60);
    while l.position().frames == 0 {
        assert!(Instant::now() < limit);
        card.pull(1);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_device_gets_the_samples_that_convert_writes() {
    for (format, rate, opts) in [
        (SampleFormat::I32, 88_200, ListenOptions::default()),
        (
            SampleFormat::F32,
            176_400,
            ListenOptions {
                rate_hz: Some(176_400),
                low_pass: LowPass::Wide,
                gain_db: 6,
            },
        ),
    ] {
        let card = Card::new(2, (8_000, 384_000), format);
        let l = start(&card, &opts).unwrap();
        assert_eq!((card.config().sample_rate, card.config().channels), (rate, 2));
        let (heard, want) = (play_out(&card, &l), converted(&opts, rate));
        assert_eq!(heard.len(), want.len());
        assert!(heard == want, "samples differ at {rate} Hz");
        assert!(want.iter().any(|v| v.abs() > 100_000), "the track is not silent");
        let p = l.position();
        assert_eq!(
            (p.frames, p.total_frames, p.rate_hz),
            (want.len() as u64 / 2, want.len() as u64 / 2, rate)
        );
        assert_eq!(p.seconds(), p.total_seconds());
    }
}

#[test]
fn pause_is_silent_and_keeps_the_place() {
    let card = Card::new(2, (88_200, 88_200), SampleFormat::I32);
    let l = start(&card, &ListenOptions::default()).unwrap();
    wait_for_sound(&card, &l);
    l.pause();
    let at = l.position();
    assert_eq!(l.state(), ListenState::Paused);
    assert!(card.pull(1000).iter().all(|&v| v == 0));
    assert_eq!(l.position(), at);
    l.play();
    let rest = play_out(&card, &l);
    let want = converted(&ListenOptions::default(), 88_200);
    assert!(rest == want[at.frames as usize * 2..]);
}

#[test]
fn stop_closes_the_device_while_the_converter_waits_for_room() {
    let card = Card::new(2, (88_200, 88_200), SampleFormat::I32);
    let l = start(&card, &ListenOptions::default()).unwrap();
    wait_for_sound(&card, &l);
    let begun = Instant::now();
    l.stop();
    assert!(begun.elapsed() < Duration::from_secs(10));
    assert!(card.line.lock().unwrap().is_none(), "the stream is closed");
}

#[test]
fn a_device_with_more_channels_gets_stereo_on_the_first_two() {
    let card = Card::new(4, (88_200, 88_200), SampleFormat::I32);
    let l = start(&card, &ListenOptions::default()).unwrap();
    let heard = play_out(&card, &l);
    let want = converted(&ListenOptions::default(), 88_200);
    assert_eq!(heard.len(), want.len() * 2);
    assert!(heard.chunks(4).zip(want.chunks(2)).all(|(h, w)| h[..2] == *w && h[2..] == [0, 0]));
}

#[test]
fn a_rate_is_taken_from_the_device_and_never_resampled() {
    let high = Card::new(2, (176_400, 192_000), SampleFormat::F32);
    let _l = start(&high, &ListenOptions::default()).unwrap();
    assert_eq!(high.config().sample_rate, 176_400);
    let low = Card::new(2, (44_100, 48_000), SampleFormat::F32);
    let e = start(&low, &ListenOptions::default()).err().unwrap();
    assert_eq!(e, "the audio device does not play 88200, 176400, 352800 Hz");
    let sixteen = Card::new(2, (8_000, 384_000), SampleFormat::I16);
    assert!(start(&sixteen, &ListenOptions::default()).is_err());
}

#[test]
fn settings_convert_refuses_are_refused() {
    let card = Card::new(2, (8_000, 384_000), SampleFormat::I32);
    for opts in [
        ListenOptions {
            rate_hz: Some(96_000),
            ..Default::default()
        },
        ListenOptions {
            gain_db: 5,
            ..Default::default()
        },
        // no such filter at this rate
        ListenOptions {
            rate_hz: Some(88_200),
            low_pass: LowPass::Wide,
            ..Default::default()
        },
    ] {
        assert!(start(&card, &opts).is_err(), "{opts:?}");
    }
}

#[test]
fn a_lost_device_is_a_failure_and_a_rerouted_one_is_not() {
    let card = Card::new(2, (88_200, 88_200), SampleFormat::I32);
    let l = start(&card, &ListenOptions::default()).unwrap();
    card.report(ErrorKind::DeviceChanged);
    card.report(ErrorKind::Xrun);
    assert_eq!((l.state(), l.underruns()), (ListenState::Playing, 1));
    card.report(ErrorKind::DeviceNotAvailable);
    assert!(matches!(l.state(), ListenState::Failed(e) if e.starts_with("audio device: ")));
}

/// A shell keeps the listener in its state, which other threads reach.
#[test]
fn the_listener_can_move_between_threads() {
    fn send<T: Send>() {}
    send::<Listener>();
}

fn iso() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/full-text.iso")
}
fn image() -> Image {
    Arc::new(std::fs::File::open(iso()).unwrap())
}

#[test]
fn a_track_of_a_disc_sounds_like_its_copy() {
    let dir = tempfile::tempdir().unwrap();
    let copy = Options {
        output_dir: dir.path().into(),
        ..Options::default()
    };
    let copied = dsdbox_sacd::copy(&IsoSource(iso()), &copy, &CancelToken::new(), &mut |_| {})
        .unwrap()
        .files;
    for (number, file) in (1..).zip(copied) {
        let card = Card::new(2, (88_200, 88_200), SampleFormat::I32);
        let source = open_track(&image(), AreaChoice::Stereo, number).unwrap();
        let l = Listener::start_on(&card, source, &ListenOptions::default()).unwrap();
        let want = converted_file(file, &ListenOptions::default(), 88_200);
        assert!(!want.is_empty() && play_out(&card, &l) == want, "track {number}");
    }
    assert!(open_track(&image(), AreaChoice::Both, 1).is_err());
}

/// Plays track 1 on `card`, which `during` serves until the sound has ended. Returns the news and the result.
fn played(card: &Card, stop: &CancelToken, during: impl Fn()) -> (Vec<PlayState>, Result<(), EngineError>) {
    let news = Mutex::new(Vec::new());
    let result = std::thread::scope(|s| {
        let tell = |state| news.lock().unwrap().push(state);
        let (news, card) = (&news, card.clone());
        let player = s.spawn(move || play_track(&card, image(), AreaChoice::Stereo, 1, stop, &tell));
        while news.lock().unwrap().is_empty() && !player.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        while !player.is_finished() {
            during();
            std::thread::sleep(Duration::from_millis(1));
        }
        player.join().unwrap()
    });
    (news.into_inner().unwrap(), result)
}

#[test]
fn a_track_plays_to_its_end_until_it_is_stopped_or_fails() {
    let card = Card::new(2, (88_200, 88_200), SampleFormat::I32);
    let serve = || {
        card.try_pull(4410);
    };
    let (news, result) = played(&card, &CancelToken::new(), serve);
    assert_eq!(news, [PlayState::Playing]);
    result.unwrap();

    let stop = CancelToken::new();
    let (news, result) = played(&card, &stop, || stop.cancel());
    assert_eq!(news, [PlayState::Playing]);
    result.unwrap();
    assert!(card.line.lock().unwrap().is_none(), "the stream is closed");

    let (_, result) = played(&card, &CancelToken::new(), || {
        if let Some(line) = card.line.lock().unwrap().as_mut() {
            (line.report)(Error::new(ErrorKind::DeviceNotAvailable));
        }
    });
    assert!(result.unwrap_err().to_string().starts_with("audio device: "));
}
