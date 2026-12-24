//! The Copy a disc page: list the disc in an ISO or a PS3, choose format and area, copy it.
//!
//! Not here yet: the MusicBrainz lookup of a loaded disc and the question about files that exist (issue 79). Until
//! then a copy leaves existing files alone and looks the disc up itself, which are the core's defaults.

use dsdbox_core::{
    check_ps3_address, AreaChoice, AreaInfo, DiscInfo, DsdContainer, Existing, IsoSpec, Job, JobId, JobResult, JobSpec, JobState, Outcome,
    Page, Ps3Spec,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ---- state

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    #[default]
    Iso,
    Ps3,
}

/// Where a disc is read from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Iso(PathBuf),
    Ps3 { host: String, port: u16 },
}

/// Tells the answer to the newest `Effect::Probe` from the answers to earlier ones.
pub type RequestId = u64;

/// A listed disc, with the area chosen for it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Loaded {
    source: Source,
    disc: DiscInfo,
    /// `None` for a disc without areas.
    area: Option<AreaChoice>,
}

/// What one of the two sources holds. Each keeps its own, so changing between them loses nothing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Slot {
    probing: Option<(RequestId, Source)>,
    loaded: Option<Loaded>,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Copying {
    #[default]
    Idle,
    /// The job is on its way to the engine and has no id yet.
    Starting {
        cancel: bool,
    },
    Running {
        job: JobId,
        pct: f64,
        message: String,
        left: String,
        cancel: bool,
    },
    Ended {
        state: JobState,
        text: String,
        folder: String,
    },
}

/// Everything the page knows. Read it through [`view`], change it through [`update`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    source: SourceKind,
    iso_path: Option<PathBuf>,
    host: String,
    /// As typed; checked on `Intent::Connect`.
    port: String,
    iso: Slot,
    ps3: Slot,
    container: DsdContainer,
    out_dir: PathBuf,
    copying: Copying,
    last_request: RequestId,
}

impl State {
    pub fn new(out_dir: PathBuf) -> Self {
        State {
            source: SourceKind::default(),
            iso_path: None,
            host: String::new(),
            port: "2002".into(),
            iso: Slot::default(),
            ps3: Slot::default(),
            container: DsdContainer::default(),
            out_dir,
            copying: Copying::default(),
            last_request: 0,
        }
    }

    fn slot(&self) -> &Slot {
        match self.source {
            SourceKind::Iso => &self.iso,
            SourceKind::Ps3 => &self.ps3,
        }
    }
    fn slot_mut(&mut self) -> &mut Slot {
        match self.source {
            SourceKind::Iso => &mut self.iso,
            SourceKind::Ps3 => &mut self.ps3,
        }
    }
    fn copy_active(&self) -> bool {
        matches!(self.copying, Copying::Starting { .. } | Copying::Running { .. })
    }

    /// Asks for the listing of `source` on the page's current side. A copy that runs goes on.
    fn probe(&mut self, source: Source) -> Effect {
        self.last_request += 1;
        let request = self.last_request;
        *self.slot_mut() = Slot {
            probing: Some((request, source.clone())),
            ..Slot::default()
        };
        if !self.copy_active() {
            self.copying = Copying::Idle; // the last result was about another disc
        }
        Effect::Probe { request, source }
    }

    fn copy_spec(&self) -> Option<JobSpec> {
        let l = self.slot().loaded.as_ref()?;
        let (out_dir, container, area) = (self.out_dir.clone(), self.container, l.area);
        Some(match l.source.clone() {
            Source::Iso(iso) => JobSpec::DiscIso(IsoSpec {
                iso,
                out_dir,
                area,
                tracks: vec![],
                container,
                lookup: true,
                existing: Existing::default(),
            }),
            Source::Ps3 { host, port } => JobSpec::DiscPs3(Ps3Spec {
                host,
                port,
                out_dir,
                container,
                area,
                tracks: vec![],
                lookup: true,
                existing: Existing::default(),
            }),
        })
    }
}

// ---- intents and effects

/// What the user did, or what came back from the engine.
// One intent exists at a time: its size does not matter, a box would only be in the way.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Intent {
    /// Show the ISO or the PS3 side of the page.
    ChooseSource(SourceKind),
    /// An ISO was chosen, dropped on the page or handed over by the system. Also reads the same one again.
    LoadIso(PathBuf),
    /// Connect to the PS3 at this address; the port as typed.
    Connect {
        host: String,
        port: String,
    },
    SetFormat(DsdContainer),
    /// Ignored for an area the disc does not have.
    SetArea(AreaChoice),
    SetOutDir(PathBuf),
    Copy,
    CancelCopy,
    /// Not from the user: the answer to an effect, or news of the copy.
    Reply(Reply),
}

/// What the front end passes on from the core.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Reply {
    /// The answer to `Effect::Probe`, with its request number.
    Probed {
        request: RequestId,
        result: Result<DiscInfo, String>,
    },
    /// The answer to `Effect::Submit`. It must arrive before any `Job` or `Finished` of that job.
    Submitted(JobId),
    /// `dsdbox_core::Event::Job`; jobs of other pages are ignored.
    Job(Job),
    /// `dsdbox_core::Event::Result`; jobs of other pages are ignored.
    Finished(JobResult),
}

/// What the front end has to do now.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Effect {
    /// List the disc (`Core::probe_iso`, `Core::probe_ps3`) and answer with `Reply::Probed`. It can take seconds.
    Probe { request: RequestId, source: Source },
    /// `Core::submit`; answer with `Reply::Submitted`.
    Submit(JobSpec),
    /// `Core::cancel`. The end of the job arrives as `Reply::Finished`.
    Cancel(JobId),
    /// Show this for a moment (a toast, the status line).
    Notice(String),
}

/// Applies one intent. The effects are to be run in order.
pub fn update(mut state: State, intent: Intent) -> (State, Vec<Effect>) {
    let s = &mut state;
    let effects = match intent {
        Intent::ChooseSource(kind) => {
            s.source = kind;
            vec![]
        }
        Intent::LoadIso(path) => {
            s.source = SourceKind::Iso;
            s.iso_path = Some(path.clone());
            vec![s.probe(Source::Iso(path))]
        }
        Intent::Connect { host, port } => {
            s.source = SourceKind::Ps3;
            s.host = host.trim().into();
            s.port = port.trim().into();
            // an unreadable port counts as 0, which the check refuses
            let (host, port) = (s.host.clone(), s.port.parse().unwrap_or(0));
            match check_ps3_address(&host, port) {
                Ok(()) => vec![s.probe(Source::Ps3 { host, port })],
                Err(e) => {
                    s.ps3 = Slot {
                        error: Some(e),
                        ..Slot::default()
                    };
                    vec![]
                }
            }
        }
        Intent::SetFormat(c) => {
            s.container = c;
            vec![]
        }
        Intent::SetArea(area) => {
            if let Some(l) = &mut s.slot_mut().loaded {
                if area_choices(&l.disc).contains(&area) {
                    l.area = Some(area);
                }
            }
            vec![]
        }
        Intent::SetOutDir(dir) => {
            s.out_dir = dir;
            vec![]
        }
        Intent::Copy if s.copy_active() => vec![],
        Intent::Copy => match s.copy_spec() {
            Some(spec) => {
                s.copying = Copying::Starting { cancel: false };
                vec![Effect::Submit(spec)]
            }
            None => vec![Effect::Notice(NO_DISC.into())],
        },
        Intent::CancelCopy => match &mut s.copying {
            Copying::Starting { cancel } => {
                *cancel = true;
                vec![]
            }
            Copying::Running { job, cancel, .. } if !*cancel => {
                *cancel = true;
                vec![Effect::Cancel(*job)]
            }
            _ => vec![],
        },
        Intent::Reply(r) => reply(s, r),
    };
    (state, effects)
}

fn reply(s: &mut State, r: Reply) -> Vec<Effect> {
    match r {
        Reply::Probed { request, result } => {
            let asked = |slot: &Slot| slot.probing.as_ref().is_some_and(|(id, _)| *id == request);
            let Some(slot) = [&mut s.iso, &mut s.ps3].into_iter().find(|slot| asked(slot)) else {
                return vec![]; // another disc was asked for meanwhile
            };
            let Some((_, source)) = slot.probing.take() else { return vec![] };
            match result {
                Ok(disc) => {
                    let area = first_area(&disc);
                    slot.loaded = Some(Loaded { source, disc, area });
                    vec![]
                }
                Err(e) => {
                    slot.error = Some(format!("Could not read the disc: {e}"));
                    vec![Effect::Notice(e)]
                }
            }
        }
        Reply::Submitted(job) => {
            let Copying::Starting { cancel } = s.copying else { return vec![] };
            s.copying = Copying::Running {
                job,
                pct: 0.0,
                message: String::new(),
                left: String::new(),
                cancel,
            };
            if cancel {
                vec![Effect::Cancel(job)]
            } else {
                vec![]
            }
        }
        Reply::Job(j) => {
            if let Copying::Running {
                job, pct, message, left, ..
            } = &mut s.copying
            {
                if *job == j.id && !j.state.is_finished() {
                    (*pct, *message, *left) = (j.pct, j.message, j.left);
                }
            }
            vec![]
        }
        Reply::Finished(r) => {
            if !matches!(s.copying, Copying::Running { job, .. } if job == r.id) {
                return vec![];
            }
            let (state, text) = match r.outcome {
                Outcome::Done => (JobState::Done, "Disc copy finished".to_string()),
                Outcome::Cancelled => (JobState::Cancelled, "Disc copy cancelled".to_string()),
                Outcome::Failed(e) => (JobState::Failed, e),
            };
            s.copying = Copying::Ended {
                state,
                text: text.clone(),
                folder: r.out_dir,
            };
            vec![Effect::Notice(text)]
        }
    }
}

/// Stereo when the disc has it, else its first area.
fn first_area(d: &DiscInfo) -> Option<AreaChoice> {
    let stereo = d.areas.iter().find(|a| a.area == AreaChoice::Stereo);
    stereo.or(d.areas.first()).map(|a| a.area)
}

/// Each area of the disc, and both together when there are two.
fn area_choices(d: &DiscInfo) -> Vec<AreaChoice> {
    let mut v: Vec<AreaChoice> = d.areas.iter().map(|a| a.area).collect();
    if v.len() > 1 {
        v.push(AreaChoice::Both);
    }
    v
}

// ---- view

const NO_DISC: &str = "Choose an ISO or connect to a PS3 first";

/// One entry of a set of choices.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Choice<T> {
    pub value: T,
    pub label: &'static str,
    pub selected: bool,
}

fn choices<T: Copy + PartialEq>(all: &[T], selected: Option<T>, label: fn(T) -> &'static str) -> Vec<Choice<T>> {
    let choice = |&value: &T| Choice {
        value,
        label: label(value),
        selected: Some(value) == selected,
    };
    all.iter().map(choice).collect()
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct TrackView {
    pub number: u32,
    pub title: String,
    /// Minutes and seconds, `4:05`.
    pub length: String,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct AreaView {
    pub name: &'static str,
    pub tracks: Vec<TrackView>,
    /// `12 tracks`
    pub count: String,
    pub length: String,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DiscView {
    pub title: String,
    /// Empty when the disc names nobody, or only repeats its title.
    pub artist: String,
    /// What to know about the disc's own text; often empty.
    pub note: String,
    /// All areas in one line.
    pub areas: String,
    /// Empty when there is nothing to choose.
    pub area_choices: Vec<Choice<AreaChoice>>,
    /// The areas a copy would take.
    pub shown: Vec<AreaView>,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ProgressView {
    /// 0 to 100; `None` until the engine has reported some progress.
    pub pct: Option<f64>,
    /// `42%`, or what is going on when there is no figure.
    pub label: String,
    /// The engine's own words, with the time left when it is known.
    pub message: String,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ResultView {
    pub state: JobState,
    pub label: &'static str,
    pub text: String,
    /// The folder to open; empty when there is none.
    pub folder: String,
}

/// The page as every front end shows it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ViewModel {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub sources: Vec<Choice<SourceKind>>,
    /// The chosen ISO; empty before one is chosen.
    pub iso_path: String,
    pub iso_name: String,
    pub host: String,
    pub port: String,
    /// Said beside the PS3 address.
    pub ps3_note: &'static str,
    /// The disc is being read.
    pub loading: bool,
    /// What the page says in place of a disc; empty when one is listed.
    pub hint: String,
    /// The hint is an error.
    pub failed: bool,
    pub disc: Option<DiscView>,
    pub formats: Vec<Choice<DsdContainer>>,
    pub out_dir: String,
    pub can_copy: bool,
    pub can_cancel: bool,
    pub progress: Option<ProgressView>,
    /// How the last copy ended.
    pub result: Option<ResultView>,
}

pub fn view(s: &State) -> ViewModel {
    let slot = s.slot();
    let loading = slot.probing.is_some();
    let hint = match (&slot.error, &slot.loaded, s.source) {
        (Some(e), _, _) => e.clone(),
        (_, Some(_), _) => String::new(),
        (_, _, SourceKind::Iso) if loading => "Reading the disc…".into(),
        (_, _, SourceKind::Ps3) if loading => "Connecting…".into(),
        (_, _, SourceKind::Iso) => "Choose an ISO to see the disc.".into(),
        (_, _, SourceKind::Ps3) => "Connect to the PS3 to list its disc.".into(),
    };
    let (progress, result) = match &s.copying {
        Copying::Idle => (None, None),
        Copying::Starting { cancel } => (Some(progress(0.0, "", "", *cancel)), None),
        Copying::Running {
            pct,
            message,
            left,
            cancel,
            ..
        } => (Some(progress(*pct, message, left, *cancel)), None),
        Copying::Ended { state, text, folder } => {
            let result = ResultView {
                state: *state,
                label: state.label(),
                text: text.clone(),
                folder: folder.clone(),
            };
            (None, Some(result))
        }
    };
    let iso = s.iso_path.as_deref();
    ViewModel {
        title: Page::Disc.title(),
        subtitle: Page::Disc.subtitle(),
        sources: choices(&[SourceKind::Iso, SourceKind::Ps3], Some(s.source), |k| match k {
            SourceKind::Iso => "ISO file",
            SourceKind::Ps3 => "PS3 / SACD Ripper",
        }),
        iso_path: iso.map(|p| p.display().to_string()).unwrap_or_default(),
        iso_name: iso
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        host: s.host.clone(),
        port: s.port.clone(),
        ps3_note: "The disc is read only from this address. The connection has no password and no encryption: \
                   use it only on a network you trust.",
        loading,
        hint,
        failed: slot.error.is_some(),
        disc: slot.loaded.as_ref().map(disc_view),
        formats: choices(&[DsdContainer::Dsf, DsdContainer::Dff], Some(s.container), |c| match c {
            DsdContainer::Dsf => "DSF",
            DsdContainer::Dff => "DFF",
        }),
        out_dir: s.out_dir.display().to_string(),
        can_copy: slot.loaded.is_some() && !s.copy_active(),
        can_cancel: matches!(
            s.copying,
            Copying::Starting { cancel: false } | Copying::Running { cancel: false, .. }
        ),
        progress,
        result,
    }
}

fn progress(pct: f64, message: &str, left: &str, cancel: bool) -> ProgressView {
    let words = [message, left].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>();
    ProgressView {
        pct: (pct > 0.0).then_some(pct),
        label: if cancel {
            "Cancelling…".into()
        } else if pct > 0.0 {
            format!("{pct:.0}%")
        } else {
            "Starting…".into()
        },
        message: words.join(": "),
    }
}

fn disc_view(l: &Loaded) -> DiscView {
    let d = &l.disc;
    let areas = d
        .areas
        .iter()
        .map(|a| format!("{} ({} ch, {})", area_label(a.area), a.channels, count(a.tracks.len())));
    let all = area_choices(d);
    let taken = |a: &&AreaInfo| l.area == Some(AreaChoice::Both) || l.area == Some(a.area);
    DiscView {
        title: if d.title.is_empty() {
            "Untitled disc".into()
        } else {
            d.title.clone()
        },
        artist: if d.artist == d.title { String::new() } else { d.artist.clone() },
        note: d.note.clone(),
        areas: if d.areas.is_empty() {
            "No areas".into()
        } else {
            areas.collect::<Vec<_>>().join(", ")
        },
        area_choices: if all.len() > 1 { choices(&all, l.area, area_label) } else { vec![] },
        shown: d.areas.iter().filter(taken).map(area_view).collect(),
    }
}

fn area_view(a: &AreaInfo) -> AreaView {
    AreaView {
        name: area_label(a.area),
        tracks: a
            .tracks
            .iter()
            .map(|t| TrackView {
                number: t.number,
                title: if t.title.is_empty() {
                    format!("Track {}", t.number)
                } else {
                    t.title.clone()
                },
                length: min_sec(t.seconds),
            })
            .collect(),
        count: count(a.tracks.len()),
        length: min_sec(a.tracks.iter().map(|t| t.seconds).sum()),
    }
}

fn area_label(a: AreaChoice) -> &'static str {
    match a {
        AreaChoice::Stereo => "Stereo",
        AreaChoice::Multichannel => "Multichannel",
        AreaChoice::Both => "Both",
    }
}

fn count(tracks: usize) -> String {
    format!("{tracks} {}", if tracks == 1 { "track" } else { "tracks" })
}

fn min_sec(seconds: f64) -> String {
    let s = seconds.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
