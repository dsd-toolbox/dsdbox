//! Plain data types shared by the engines, the `Core` and every shell. All of them are
//! `serde` types, so a shell can hand them to a web view or a terminal as JSON.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The pages of the app, in navigation order.
pub const PAGES: [Page; 6] = [
    Page::Disc,
    Page::Convert,
    Page::Upsample,
    Page::Measure,
    Page::Library,
    Page::Results,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Disc,
    Convert,
    Upsample,
    Results,
    Measure,
    Library,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Disc => "Copy a disc",
            Page::Convert => "Convert",
            Page::Upsample => "Upsample",
            Page::Results => "Results",
            Page::Measure => "Measure",
            Page::Library => "Library",
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Disc => "Read a disc image, or a disc in a PS3 over the network.",
            Page::Convert => "Turn DSF and DFF files into PCM.",
            Page::Upsample => "Raise DSD files to a higher DSD rate.",
            Page::Results => "Every finished job, kept until you remove it.",
            Page::Measure => "Check what a converter does to your files.",
            Page::Library => "Show your disc images as folders of tracks, with sacdfs.",
        }
    }
}

pub type JobId = u64;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn label(self) -> &'static str {
        match self {
            JobState::Queued => "Queued",
            JobState::Running => "Running",
            JobState::Done => "Done",
            JobState::Failed => "Failed",
            JobState::Cancelled => "Cancelled",
        }
    }
    pub fn is_finished(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed | JobState::Cancelled)
    }
}

/// Which engine a job runs on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Convert,
    Upsample,
    DiscIso,
    DiscPs3,
    Measure,
    Analyse,
}

impl JobKind {
    pub fn label(self) -> &'static str {
        match self {
            JobKind::Convert => "Convert",
            JobKind::Upsample => "Upsample",
            JobKind::DiscIso => "Copy a disc (ISO)",
            JobKind::DiscPs3 => "Copy a disc (PS3)",
            JobKind::Measure => "Measure",
            JobKind::Analyse => "Quick check",
        }
    }
}

/// PCM file formats the app writes itself (FLAC and Ogg FLAC through libFLAC, the rest in Rust).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcmFormat {
    #[default]
    Wav,
    Flac,
    /// FLAC in an Ogg container (`.oga`).
    OggFlac,
    Aiff,
    /// 16-bit only: the encoder crate has no 24-bit path.
    Alac,
}

impl PcmFormat {
    pub fn ext(self) -> &'static str {
        match self {
            PcmFormat::Wav => "wav",
            PcmFormat::Flac => "flac",
            PcmFormat::OggFlac => "oga",
            PcmFormat::Aiff => "aiff",
            PcmFormat::Alac => "m4a",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PcmFormat::Wav => "WAV",
            PcmFormat::Flac => "FLAC",
            PcmFormat::OggFlac => "Ogg FLAC",
            PcmFormat::Aiff => "AIFF",
            PcmFormat::Alac => "ALAC",
        }
    }
}

/// What to do with an output file that is already there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existing {
    /// Leave it, write nothing (the default: nothing is overwritten unless the user chooses it).
    #[default]
    Skip,
    Replace,
    /// Keep it and write the new file as `name (2)`.
    KeepBoth,
}

/// What a finished copy, conversion or upsampling did with its files. Sent as the job result's `data`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// New files.
    pub written: usize,
    /// Files left alone because they were already there.
    pub skipped: usize,
    /// Files that were there and were replaced.
    pub replaced: usize,
    pub failed: usize,
    /// The folder the files are in.
    pub folder: String,
}

impl Summary {
    pub fn text(&self) -> String {
        format!(
            "{} written, {} skipped (already there), {} replaced, {} failed",
            self.written, self.skipped, self.replaced, self.failed
        )
    }
}

/// Which of the planned output files already exist.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ExistingCheck {
    pub total: usize,
    pub existing: usize,
    /// The folder of the first file.
    pub folder: String,
}

/// What one job is expected to write and take.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileEstimate {
    /// False when the input cannot be read or does not say how long it is; the figures are then 0.
    pub known: bool,
    /// Size of the output.
    pub bytes: u64,
    /// Size of the temporary file next to it.
    pub temp_bytes: u64,
    /// Working time.
    pub seconds: f64,
}

/// What a queue of jobs is expected to write and take. See `Core::estimate`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    /// One entry per job, in the order asked.
    pub files: Vec<FileEstimate>,
    pub bytes: u64,
    pub seconds: f64,
    /// Free bytes on the output disk, when the system says.
    pub free: Option<u64>,
    /// False: the output does not fit on the disk.
    pub fits: bool,
    /// More than 20 GB of output.
    pub large: bool,
}

/// Disk space and time for a list of jobs, before they start (`Core::check_start`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StartCheck {
    /// Free space needed, at most: every result plus the largest temporary file.
    pub need_bytes: u64,
    /// `None` when the system does not say.
    pub free_bytes: Option<u64>,
    /// Estimated run time, once a job with the same settings has finished in this session.
    pub seconds: Option<f64>,
    pub enough: bool,
    /// The same in words for the UI, with the number of files left out; empty when there is nothing to say.
    pub text: String,
}

fn bits24() -> u32 {
    24
}

/// Which low-pass filter a DSD input goes through. Upsampling uses it for DSD64 input only.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LowPass {
    /// The engine's own choice. Upsampling: flat to 30 kHz, gone by 70 kHz. PCM: the same as `Standard`.
    #[default]
    Auto,
    /// Flat to 30 kHz, gone by 36 kHz.
    Low,
    /// Flat to 40 kHz, gone by 48 kHz.
    Standard,
    /// Flat to 80 kHz, gone by 88 to 96 kHz. Not for 88.2 kHz PCM.
    Wide,
}

/// DSD to PCM. `dsd2pcm` produces 24-bit samples; 16-bit output is requantized with TPDF
/// dither (a fixed seed, so the output is reproducible). FLAC is written with libFLAC,
/// WAV with `dsd2pcm`, AIFF by the core.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConvertSpec {
    pub input: PathBuf,
    pub out_dir: PathBuf,
    /// 88200, 176400 or 352800.
    pub rate_hz: u32,
    #[serde(default)]
    pub format: PcmFormat,
    /// 16 or 24.
    #[serde(default = "bits24")]
    pub bits: u32,
    #[serde(default)]
    pub existing: Existing,
    #[serde(default)]
    pub low_pass: LowPass,
    /// 0 (the default), 3 or 6. Peaks above full scale are clipped and counted.
    #[serde(default)]
    pub gain_db: i32,
}

/// DSD or PCM to a higher DSD rate.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpsampleSpec {
    pub input: PathBuf,
    pub out_dir: PathBuf,
    /// 64 (PCM input only), 128, 256, 512 or 1024.
    pub mult: u32,
    /// Output container.
    #[serde(default)]
    pub container: DsdContainer,
    #[serde(default)]
    pub existing: Existing,
    #[serde(default)]
    pub low_pass: LowPass,
    /// -6 (the default: legal input is never limited), -3 or 0. Peaks that are too loud are limited and counted.
    #[serde(default = "upsample_gain")]
    pub gain_db: i32,
    /// Order of the noise shaping: 5 to 8, at DSD128 5 to 7. 6 is the default.
    #[serde(default = "upsample_order")]
    pub order: u32,
}

/// The defaults of `UpsampleSpec::gain_db` and `UpsampleSpec::order`.
pub const UPSAMPLE_GAIN_DB: i32 = -6;
pub const UPSAMPLE_ORDER: u32 = 6;

fn upsample_gain() -> i32 {
    UPSAMPLE_GAIN_DB
}

fn upsample_order() -> u32 {
    UPSAMPLE_ORDER
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DsdContainer {
    #[default]
    Dsf,
    Dff,
}

impl DsdContainer {
    pub fn ext(self) -> &'static str {
        match self {
            DsdContainer::Dsf => "dsf",
            DsdContainer::Dff => "dff",
        }
    }
}

/// Which area of an SACD to copy. A listing ([`AreaInfo`]) only ever names one of the first two.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaChoice {
    Stereo,
    Multichannel,
    /// Every area the disc has, each in its own album folder.
    Both,
}

/// Extract tracks of an SACD ISO to DSF or DFF (the `dsdbox-sacd` crate).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IsoSpec {
    pub iso: PathBuf,
    pub out_dir: PathBuf,
    /// `None`: stereo if the disc has it, else the first area.
    #[serde(default)]
    pub area: Option<AreaChoice>,
    /// Track numbers; empty means all.
    #[serde(default)]
    pub tracks: Vec<u32>,
    #[serde(default)]
    pub container: DsdContainer,
    /// Look the disc up on MusicBrainz and embed the front cover (needs the network; on by default).
    #[serde(default = "yes")]
    pub lookup: bool,
    #[serde(default)]
    pub existing: Existing,
}

/// Copy a disc in a PS3 running SACD Ripper, over the network.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ps3Spec {
    pub host: String,
    pub port: u16,
    pub out_dir: PathBuf,
    #[serde(default)]
    pub container: DsdContainer,
    #[serde(default)]
    pub area: Option<AreaChoice>,
    #[serde(default)]
    pub tracks: Vec<u32>,
    /// Look the disc up on MusicBrainz and embed the front cover (needs the network; on by default).
    #[serde(default = "yes")]
    pub lookup: bool,
    #[serde(default)]
    pub existing: Existing,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasureProfile {
    #[default]
    Quick,
    Full,
}

/// Run `audioproof` against a converter.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeasureSpec {
    /// An `audioproof` preset: `reference`, `dsd2pcm`, `sox-dsd`, `sacd_extract`.
    pub converter: String,
    #[serde(default)]
    pub profile: MeasureProfile,
    pub out_dir: PathBuf,
}

/// Quick check of a file (`audioproof`). DSF and DFF: levels, dynamic range, bands, spectrum. WAV, FLAC, AIFF
/// and ALAC (m4a): levels and dynamic range.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AnalyseSpec {
    pub input: PathBuf,
    /// Where `<name>.analysis.json` is written.
    pub out_dir: PathBuf,
    /// DSD files only.
    #[serde(default)]
    pub spectrum: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobSpec {
    Convert(ConvertSpec),
    Upsample(UpsampleSpec),
    DiscIso(IsoSpec),
    DiscPs3(Ps3Spec),
    Measure(MeasureSpec),
    Analyse(AnalyseSpec),
}

impl JobSpec {
    pub fn kind(&self) -> JobKind {
        match self {
            JobSpec::Convert(_) => JobKind::Convert,
            JobSpec::Upsample(_) => JobKind::Upsample,
            JobSpec::DiscIso(_) => JobKind::DiscIso,
            JobSpec::DiscPs3(_) => JobKind::DiscPs3,
            JobSpec::Measure(_) => JobKind::Measure,
            JobSpec::Analyse(_) => JobKind::Analyse,
        }
    }
    /// What the job reads: a file, `host:port` or a converter name.
    pub fn input_label(&self) -> String {
        match self {
            JobSpec::Convert(s) => s.input.display().to_string(),
            JobSpec::Upsample(s) => s.input.display().to_string(),
            JobSpec::DiscIso(s) => s.iso.display().to_string(),
            JobSpec::DiscPs3(s) => format!("{}:{}", s.host, s.port),
            JobSpec::Measure(s) => s.converter.clone(),
            JobSpec::Analyse(s) => s.input.display().to_string(),
        }
    }
    pub fn out_dir(&self) -> &std::path::Path {
        match self {
            JobSpec::Convert(s) => &s.out_dir,
            JobSpec::Upsample(s) => &s.out_dir,
            JobSpec::DiscIso(s) => &s.out_dir,
            JobSpec::DiscPs3(s) => &s.out_dir,
            JobSpec::Measure(s) => &s.out_dir,
            JobSpec::Analyse(s) => &s.out_dir,
        }
    }
    /// A short description of the settings, for lists.
    pub fn preset_label(&self) -> String {
        match self {
            JobSpec::Convert(s) => format!("{} {}-bit / {} kHz", s.format.label(), s.bits, s.rate_hz as f64 / 1000.0),
            JobSpec::Upsample(s) => format!("DSD{} {}", s.mult, s.container.ext().to_uppercase()),
            JobSpec::DiscIso(s) => s.container.ext().to_uppercase(),
            JobSpec::DiscPs3(s) => s.container.ext().to_uppercase(),
            JobSpec::Measure(s) => format!("{:?}", s.profile),
            JobSpec::Analyse(s) => {
                if s.spectrum {
                    "with spectrum".into()
                } else {
                    "levels".into()
                }
            }
        }
    }
}

/// A job as the shells see it. Sent as a snapshot in every `Event::Job`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: JobId,
    pub kind: JobKind,
    pub spec: JobSpec,
    /// Display name: the input's file name, or `host:port`.
    pub name: String,
    pub input: String,
    pub preset: String,
    pub state: JobState,
    /// 0 to 100.
    pub pct: f64,
    /// Latest status line from the engine.
    pub message: String,
    pub elapsed_ms: u64,
    /// Time left in words (`about 3 min left`); empty until there is enough progress to tell.
    #[serde(default)]
    pub left: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", content = "error", rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Failed(String),
    Cancelled,
}

/// A finished job, as listed on the Results page.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobResult {
    pub id: JobId,
    pub kind: JobKind,
    pub name: String,
    pub input: String,
    pub preset: String,
    /// The main output file (or folder when there are several files).
    pub output: String,
    pub outputs: Vec<String>,
    /// The folder to show for "open folder".
    pub out_dir: String,
    pub duration_ms: u64,
    /// Serialized flat: `outcome` (`done|failed|cancelled`) and, for a failure, `error`.
    #[serde(flatten)]
    pub outcome: Outcome,
    /// Engine notes: clipped samples, input and output rates, report text.
    pub detail: String,
    /// The engine's structured result (Analyse: the `audioproof` results object).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// What a worker sends to the shell.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    /// A job was added or changed (state, progress, message).
    Job(Job),
    /// A job finished; the same record is in `Core::results`.
    Result(JobResult),
    /// A job was removed from the list.
    Removed(JobId),
    /// The lookup of a loaded disc started, finished or failed.
    Lookup(LookupInfo),
    /// Listening to a disc's track started, came to its end or failed.
    Play(PlayNews),
}

/// How listening to a track goes. There is none after [`crate::Core::stop_playing`], nor of a track that another one replaced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayNews {
    /// The number that `Core::play_iso` or `Core::play_ps3` was given.
    pub request: u64,
    pub state: PlayState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    Playing,
    /// The whole track was played.
    Ended,
    Failed(String),
}

// ---- disc information

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackInfo {
    pub number: u32,
    pub title: String,
    pub seconds: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AreaInfo {
    pub area: AreaChoice,
    pub channels: u32,
    pub tracks: Vec<TrackInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscInfo {
    pub title: String,
    /// The album artist, or the disc artist when the album has none; empty when the disc names nobody.
    #[serde(default)]
    pub artist: String,
    /// A correction made to the disc's own text, in words for the UI (empty: none).
    #[serde(default)]
    pub note: String,
    pub areas: Vec<AreaInfo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookupStatus {
    Running,
    Matched,
    /// The service answered and knows no such release.
    NoMatch,
    /// The service could not be reached or was busy.
    Failed,
    /// The app runs in a Flatpak without network access: nothing was asked.
    NoNetwork,
}

/// The MusicBrainz lookup started when a disc was loaded, as the listing shows it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LookupInfo {
    /// Identifies the disc: see `Core::lookup_iso`.
    pub key: String,
    pub status: LookupStatus,
    pub title: String,
    pub artist: String,
    pub year: String,
    /// The cover as a `data:` URL, when there is one.
    pub cover: Option<String>,
}

// ---- tool status

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolStatus {
    pub installed: bool,
    pub path: String,
    pub version: String,
    /// Why it is not usable, in words for the UI.
    pub problem: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConverterInfo {
    pub name: String,
    pub available: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeasureStatus {
    pub tool: ToolStatus,
    pub converters: Vec<ConverterInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ps3Status {
    pub tool: ToolStatus,
    pub reachable: bool,
    pub message: String,
}
