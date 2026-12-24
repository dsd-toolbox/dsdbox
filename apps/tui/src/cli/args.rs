//! The command line of `dsdbox`: clap definitions only, so that `build.rs` can include this file to generate the
//! shell completions and the man page from the same text the program parses.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// dsdbox: measure, convert and upsample DSD audio, and copy SACD and PS3 discs. With no command it starts
/// the terminal app; press ? inside for keys (NO_COLOR is respected).
#[derive(Parser)]
#[command(name = "dsdbox", version, args_conflicts_with_subcommands = true)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
    /// Draw with plain ASCII (also automatic when the locale is not UTF-8)
    #[arg(long)]
    pub ascii: bool,
    /// Simulate all work with timers instead of using the core
    #[arg(long)]
    pub demo: bool,
    /// Output folder (default ~/Music/dsdbox)
    #[arg(long, value_name = "DIR")]
    pub out: Option<String>,
    /// Render every page to text files and exit (no terminal needed)
    #[arg(long, value_name = "DIR")]
    pub dump: Option<String>,
    /// Files to open: DSF and DFF files go to Convert and Upsample, a disc image (.iso) opens Copy a disc
    #[arg(value_name = "FILE")]
    pub files: Vec<String>,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
pub enum Cmd {
    /// Copy SACDs from an ISO image or a PS3 (SACD Ripper) to DSF or DSDIFF files
    Copy(CopyArgs),
    /// Raise DSD or PCM files to a higher DSD rate
    Upsample(UpsampleArgs),
    /// Turn DSF and DFF files into PCM (WAV, FLAC, Ogg FLAC, AIFF, ALAC)
    Convert(ConvertArgs),
    /// Measure a DSD file: levels, dynamic range, bands
    Measure(MeasureArgs),
    /// List the DSD converters installed on this computer (FFmpeg, SoX, SoX_ng, dsd2pcm)
    Converters(ConvertersArgs),
    /// Print the contents of SACD ISO images, or of a disc in a PS3
    Info(InfoArgs),
    /// Submit a disc's ISRCs to MusicBrainz (the recordings of the matching release)
    IsrcSubmit(IsrcArgs),
    /// Show where the settings file is, show it, or reset it
    Settings(SettingsArgs),
    /// Serve an ISO like a PS3 running SACD Ripper (for testing network clients)
    #[command(hide = true)]
    Ps3sim(Ps3simArgs),
}

#[derive(Args)]
pub struct CopyArgs {
    /// Output format: dsf, dff (DSDIFF, DST decoded) or dff-dst (DSDIFF keeping DST)
    #[arg(short = 'f', long, default_value = "dsf")]
    pub format: String,
    /// Output folder (default ~/Music/dsdbox)
    #[arg(short = 'o', long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    #[arg(long)]
    pub dir_template: Option<String>,
    #[arg(long)]
    pub file_template: Option<String>,
    #[arg(long)]
    pub stereo_edition: Option<String>,
    #[arg(long)]
    pub multichannel_edition: Option<String>,
    /// stereo, multichannel (or multi) or both
    #[arg(short = 'a', long, alias = "areas", default_value = "stereo", value_name = "AREA")]
    pub area: String,
    /// This is disc N of an M-disc set
    #[arg(long, value_name = "N/M")]
    pub disc: Option<String>,
    /// Only these tracks, e.g. 1,4,5
    #[arg(short = 't', long)]
    pub tracks: Option<String>,
    #[arg(long)]
    pub pauses: bool,
    #[arg(long)]
    pub allow_silence: bool,
    #[arg(long)]
    pub salvage: bool,
    /// Read the area up to a track far into it instead of starting there provisionally
    /// (exact on a well-formed disc; slower from a network share)
    #[arg(long)]
    pub exact: bool,
    #[arg(long, hide = true)]
    pub seek_min_gap: Option<u64>,
    #[arg(long)]
    pub overwrite: bool,
    #[arg(long)]
    pub portable_names: bool,
    /// ID3 version for DSF (3 or 4)
    #[arg(long, default_value_t = 3)]
    pub id3_version: u8,
    /// Show the paths only
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// Value of the ENCODER tag
    #[arg(long)]
    pub encoder: Option<String>,
    /// Worker threads for DST decoding (default: all CPUs)
    #[arg(short = 'j', long)]
    pub jobs: Option<usize>,
    /// One JSON object per progress event on standard output
    #[arg(long, alias = "progress-json")]
    pub json: bool,
    /// Do not look the disc up on MusicBrainz (the lookup is on by default)
    #[arg(long)]
    pub no_musicbrainz: bool,
    /// Use this MusicBrainz release (an id) instead of searching
    #[arg(long)]
    pub mb_release: Option<String>,
    /// Search MusicBrainz by title and artist when the barcode and catalogue number find nothing
    #[arg(long)]
    pub mb_text_search: bool,
    /// Do not embed the front cover (the cover file is still saved)
    #[arg(long)]
    pub no_cover: bool,
    /// Cover size: 250, 500, 1200 or full
    #[arg(long, default_value = "1200")]
    pub cover_size: String,
    /// Name of the cover file saved next to the tracks ("" for none)
    #[arg(long, default_value = "cover.jpg")]
    pub cover_file: String,
    /// Developer: answer MusicBrainz and cover requests from the recordings in this folder
    #[arg(long, hide = true)]
    pub mb_replay: Option<PathBuf>,
    /// Developer: record the MusicBrainz and cover responses into this folder
    #[arg(long, hide = true)]
    pub mb_record: Option<PathBuf>,
    /// SACD ISO images, or ps3://HOST[:PORT] (also HOST:PORT) for a disc in a PS3
    #[arg(required = true, value_name = "ISO|ps3://HOST")]
    pub images: Vec<String>,
}

#[derive(Args)]
pub struct InfoArgs {
    /// Emit JSON
    #[arg(long)]
    pub json: bool,
    /// SACD ISO images, or ps3://HOST[:PORT] (also HOST:PORT) for a disc in a PS3
    #[arg(required = true, value_name = "ISO|ps3://HOST")]
    pub images: Vec<String>,
}

#[derive(Args)]
pub struct IsrcArgs {
    /// MusicBrainz user name (asked for on standard input when absent)
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Show the release, the ISRCs and the request that would be sent; send nothing. The
    /// lookup of the release is still made (read only), and no password is asked for.
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// Use this MusicBrainz release (an id) instead of searching
    #[arg(long)]
    pub mb_release: Option<String>,
    /// Search MusicBrainz by title and artist when the barcode and catalogue number find nothing
    #[arg(long)]
    pub mb_text_search: bool,
    /// Developer: answer MusicBrainz requests from the recordings in this folder
    #[arg(long, hide = true)]
    pub mb_replay: Option<PathBuf>,
    /// The SACD ISO image
    pub image: String,
}

#[derive(Args)]
pub struct UpsampleArgs {
    /// Target DSD rate as a multiple of 44.1 kHz: 64 (PCM input only), 128, 256, 512 or 1024
    #[arg(long, default_value_t = 256, value_name = "N")]
    pub rate: u32,
    /// Output container: dsf or dff
    #[arg(long, default_value = "dsf")]
    pub container: String,
    /// Output folder (default ~/Music/dsdbox)
    #[arg(short = 'o', long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// What to do with a file of an earlier run that is already there: skip, replace or keep-both
    #[arg(long, default_value = "skip")]
    pub existing: String,
    /// One JSON object per finished file on standard output
    #[arg(long)]
    pub json: bool,
    /// DSF, DFF, WAV or FLAC files
    #[arg(required = true, value_name = "FILE")]
    pub files: Vec<PathBuf>,
}

#[derive(Args)]
pub struct ConvertArgs {
    /// Output format: wav, flac, oga (Ogg FLAC), aiff or alac (16-bit only)
    #[arg(long, default_value = "flac")]
    pub to: String,
    /// Bits per sample: 16 or 24
    #[arg(long, default_value_t = 24)]
    pub bits: u32,
    /// PCM sample rate in Hz: 88200, 176400 or 352800
    #[arg(long, default_value_t = 176_400, value_name = "HZ")]
    pub pcm_rate: u32,
    /// Output folder (default ~/Music/dsdbox)
    #[arg(short = 'o', long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// What to do with a file of an earlier run that is already there: skip, replace or keep-both
    #[arg(long, default_value = "skip")]
    pub existing: String,
    /// One JSON object per finished file on standard output
    #[arg(long)]
    pub json: bool,
    /// DSF or DFF files
    #[arg(required = true, value_name = "FILE")]
    pub files: Vec<PathBuf>,
}

#[derive(Args)]
pub struct MeasureArgs {
    /// Also compute the spectrum
    #[arg(long)]
    pub spectrum: bool,
    /// Folder for `<name>.analysis.json` (default: the current folder)
    #[arg(short = 'o', long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Print the results as JSON
    #[arg(long)]
    pub json: bool,
    /// A DSF or DFF file
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
}

#[derive(Args)]
pub struct ConvertersArgs {
    /// Print the list as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Args)]
pub struct SettingsArgs {
    #[command(subcommand)]
    pub action: SettingsAction,
}

#[derive(Subcommand, Clone, Copy)]
pub enum SettingsAction {
    /// Print the path of settings.toml
    Path,
    /// Print the settings file, or say that there is none (the defaults apply)
    Show,
    /// Delete the settings file, back to the defaults
    Reset,
}

#[derive(Args)]
pub struct Ps3simArgs {
    pub image: PathBuf,
    /// Address to listen on (a free port with 127.0.0.1:0)
    #[arg(long, default_value = "127.0.0.1:2002")]
    pub listen: std::net::SocketAddr,
    /// Bytes per second the PS3 drive delivers (0: unlimited)
    #[arg(long, default_value_t = 0.0)]
    pub rate: f64,
    /// Seconds of delay per request
    #[arg(long, default_value_t = 0.0)]
    pub latency: f64,
}
