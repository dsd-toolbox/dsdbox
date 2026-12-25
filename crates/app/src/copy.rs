//! The Copy a disc page: list the disc in an ISO or a PS3, look its names up, choose format and area, copy it.
//!
//! A listed disc is looked up on MusicBrainz at once, unless the user turned that off; the copy uses what was found.
//! Before a copy starts, the files it would write are checked: when some are there already, the page asks what to
//! do with them.
//!
//! A track can be listened to before the copy, in a build that has sound (`State::with_listening`).

use dsdbox_core::{
    check_ps3_address, lookup_key_iso, lookup_key_ps3, AreaChoice, AreaInfo, DiscInfo, DsdContainer, Existing, ExistingCheck, IsoSpec, Job,
    JobId, JobResult, JobSpec, JobState, LookupInfo, LookupStatus, Outcome, Page, PlayNews, PlayState, Ps3Spec, Summary,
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

impl Source {
    /// The disc's name in `LookupInfo::key` and `Core::lookup_cancel`.
    pub fn lookup_key(&self) -> String {
        match self {
            Source::Iso(path) => lookup_key_iso(path),
            Source::Ps3 { host, port } => lookup_key_ps3(host, *port),
        }
    }
}

/// Tells the answer to the newest `Effect::Probe`, `Effect::CheckExisting` or `Effect::Play` from the answers to earlier ones.
pub type RequestId = u64;

/// A listed disc, with the area chosen for it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Loaded {
    source: Source,
    disc: DiscInfo,
    /// `None` for a disc without areas.
    area: Option<AreaChoice>,
    /// The newest news of its lookup; `None` until there is some, and when lookups are off.
    lookup: Option<LookupInfo>,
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
    /// The core counts the files that are there already.
    Checking {
        request: RequestId,
        spec: JobSpec,
    },
    /// The user is asked what to do with them.
    Asking {
        spec: JobSpec,
        found: ExistingCheck,
    },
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

/// The track that is listened to.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Playing {
    request: RequestId,
    side: SourceKind,
    area: AreaChoice,
    track: u32,
    /// The sound has started.
    started: bool,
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
    /// Discs are looked up on MusicBrainz.
    lookup: bool,
    container: DsdContainer,
    out_dir: PathBuf,
    copying: Copying,
    /// Tracks can be listened to.
    listening: bool,
    playing: Option<Playing>,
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
            lookup: true,
            container: DsdContainer::default(),
            out_dir,
            copying: Copying::default(),
            listening: false,
            playing: None,
            last_request: 0,
        }
    }

    /// Offers to play the tracks, or not: for `dsdbox_core::CAN_LISTEN`. Off at first.
    pub fn with_listening(self, on: bool) -> Self {
        State { listening: on, ..self }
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
    /// From the check for existing files to the end of the job.
    fn copy_active(&self) -> bool {
        !matches!(self.copying, Copying::Idle | Copying::Ended { .. })
    }
    fn next_request(&mut self) -> RequestId {
        self.last_request += 1;
        self.last_request
    }

    /// The PS3 serves one client at a time, so a copy and a track do not go together there.
    fn ps3_is_busy(&self) -> bool {
        self.source == SourceKind::Ps3 && self.copy_active()
    }
    /// The page shows this track, and it can be played now.
    fn can_play(&self, area: AreaChoice, track: u32) -> bool {
        let listed = self.slot().loaded.as_ref();
        let area = listed.and_then(|l| l.disc.areas.iter().find(|a| a.area == area && is_shown(a, l.area)));
        self.listening && !self.ps3_is_busy() && area.is_some_and(|a| has_sound(a) && a.tracks.iter().any(|t| t.number == track))
    }

    /// Asks for the listing of `source` on the page's current side. A copy that runs goes on.
    fn probe(&mut self, source: Source) -> Effect {
        let request = self.next_request();
        *self.slot_mut() = Slot {
            probing: Some((request, source.clone())),
            ..Slot::default()
        };
        if !self.copy_active() {
            self.copying = Copying::Idle; // the last result was about another disc
        }
        Effect::Probe { request, source }
    }

    /// The copy as the page is set now, with existing files left alone.
    fn copy_spec(&self) -> Option<JobSpec> {
        let l = self.slot().loaded.as_ref()?;
        let (out_dir, container, area, lookup) = (self.out_dir.clone(), self.container, l.area, self.lookup);
        Some(match l.source.clone() {
            Source::Iso(iso) => JobSpec::DiscIso(IsoSpec {
                iso,
                out_dir,
                area,
                tracks: vec![],
                container,
                lookup,
                existing: Existing::default(),
            }),
            Source::Ps3 { host, port } => JobSpec::DiscPs3(Ps3Spec {
                host,
                port,
                out_dir,
                container,
                area,
                tracks: vec![],
                lookup,
                existing: Existing::default(),
            }),
        })
    }

    fn submit(&mut self, mut spec: JobSpec, choice: Existing) -> Effect {
        if let JobSpec::DiscIso(IsoSpec { existing, .. }) | JobSpec::DiscPs3(Ps3Spec { existing, .. }) = &mut spec {
            *existing = choice;
        }
        self.copying = Copying::Starting { cancel: false };
        Effect::Submit(spec)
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
    /// Look discs up on MusicBrainz, or stop doing so. Applies at once to the discs that are listed.
    SetLookup(bool),
    Copy,
    /// The answer to `ViewModel::prompt`. `CancelCopy` closes the question without a copy.
    AnswerExisting(Existing),
    CancelCopy,
    /// Listen to this track, in place of the one that plays. Ignored when the view does not offer it.
    Play {
        area: AreaChoice,
        track: u32,
    },
    /// End the sound.
    Stop,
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
    /// `dsdbox_core::Event::Lookup`; news of other discs is ignored.
    Lookup(LookupInfo),
    /// The answer to `Effect::CheckExisting`, with its request number.
    Checked {
        request: RequestId,
        result: Result<ExistingCheck, String>,
    },
    /// The answer to `Effect::Submit`. It must arrive before any `Job` or `Finished` of that job.
    Submitted(JobId),
    /// `dsdbox_core::Event::Job`; jobs of other pages are ignored.
    Job(Job),
    /// `dsdbox_core::Event::Result`; jobs of other pages are ignored.
    Finished(JobResult),
    /// `dsdbox_core::Event::Play`; news of a track that was stopped or replaced is ignored.
    Play(PlayNews),
}

/// What the front end has to do now.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Effect {
    /// List the disc (`Core::probe_iso`, `Core::probe_ps3`) and answer with `Reply::Probed`. It can take seconds.
    Probe { request: RequestId, source: Source },
    /// `Core::lookup_iso`, `Core::lookup_ps3`. The news arrives as `Reply::Lookup`.
    Lookup(Source),
    /// `Core::lookup_cancel` with this key. There is no answer.
    CancelLookup(String),
    /// `Core::check_existing` for this one job; answer with `Reply::Checked`. It waits for a running lookup, which
    /// can take minutes.
    CheckExisting { request: RequestId, spec: JobSpec },
    /// `Core::submit`; answer with `Reply::Submitted`.
    Submit(JobSpec),
    /// `Core::cancel`. The end of the job arrives as `Reply::Finished`.
    Cancel(JobId),
    /// `Core::play_iso`, `Core::play_ps3`. The news arrives as `Reply::Play`. A track that plays is replaced.
    Play {
        request: RequestId,
        source: Source,
        area: AreaChoice,
        track: u32,
    },
    /// `Core::stop_playing`. There is no answer.
    StopPlaying,
    /// Show this for a moment (a toast, the status line).
    Notice(String),
}

/// Applies one intent. The effects are to be run in order.
pub fn update(mut state: State, intent: Intent) -> (State, Vec<Effect>) {
    let s = &mut state;
    let mut effects = match intent {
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
        Intent::SetLookup(on) if on == s.lookup => vec![],
        Intent::SetLookup(on) => {
            s.lookup = on;
            let listed = [&mut s.iso, &mut s.ps3].into_iter().filter_map(|slot| slot.loaded.as_mut());
            listed
                .map(|l| {
                    l.lookup = None;
                    if on {
                        Effect::Lookup(l.source.clone())
                    } else {
                        Effect::CancelLookup(l.source.lookup_key())
                    }
                })
                .collect()
        }
        Intent::Copy if s.copy_active() => vec![],
        Intent::Copy => match s.copy_spec() {
            Some(spec) => {
                let request = s.next_request();
                s.copying = Copying::Checking {
                    request,
                    spec: spec.clone(),
                };
                vec![Effect::CheckExisting { request, spec }]
            }
            None => vec![Effect::Notice(NO_DISC.into())],
        },
        Intent::AnswerExisting(existing) => match std::mem::take(&mut s.copying) {
            Copying::Asking { spec, .. } => vec![s.submit(spec, existing)],
            other => {
                s.copying = other;
                vec![]
            }
        },
        Intent::CancelCopy => match &mut s.copying {
            // nothing has started: there is nothing to stop, and a late answer to the check is ignored
            Copying::Checking { .. } | Copying::Asking { .. } => {
                s.copying = Copying::Idle;
                vec![]
            }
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
        Intent::Play { area, track } if s.can_play(area, track) => {
            let request = s.next_request();
            s.playing = Some(Playing {
                request,
                side: s.source,
                area,
                track,
                started: false,
            });
            let source = s.slot().loaded.as_ref().map(|l| l.source.clone());
            source
                .map(|source| Effect::Play {
                    request,
                    source,
                    area,
                    track,
                })
                .into_iter()
                .collect()
        }
        Intent::Play { .. } => vec![],
        Intent::Stop => s.playing.take().map(|_| Effect::StopPlaying).into_iter().collect(),
        Intent::Reply(r) => reply(s, r),
    };
    // No sound without its row on the page: that is where it is stopped. The stop comes first, for the PS3 to be free.
    let to_ps3 = |e: &Effect| matches!(e, Effect::Lookup(Source::Ps3 { .. }));
    let ends = |p: &Playing| p.side != s.source || !s.can_play(p.area, p.track) || p.side == SourceKind::Ps3 && effects.iter().any(to_ps3);
    if s.playing.as_ref().is_some_and(ends) {
        s.playing = None;
        effects.insert(0, Effect::StopPlaying);
    }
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
                    let effects = if s.lookup { vec![Effect::Lookup(source.clone())] } else { vec![] };
                    slot.loaded = Some(Loaded {
                        source,
                        disc,
                        area,
                        lookup: None,
                    });
                    effects
                }
                Err(e) => {
                    slot.error = Some(format!("Could not read the disc: {e}"));
                    vec![Effect::Notice(e)]
                }
            }
        }
        Reply::Lookup(info) => {
            let listed = [&mut s.iso, &mut s.ps3].into_iter().filter_map(|slot| slot.loaded.as_mut());
            if s.lookup {
                for l in listed.filter(|l| l.source.lookup_key() == info.key) {
                    l.lookup = Some(info.clone());
                }
            }
            vec![]
        }
        Reply::Checked { request, result } => {
            let spec = match &s.copying {
                Copying::Checking { request: asked, spec } if *asked == request => spec.clone(),
                _ => return vec![], // cancelled meanwhile
            };
            match result {
                Ok(found) if found.existing > 0 => {
                    s.copying = Copying::Asking { spec, found };
                    vec![]
                }
                Ok(_) => vec![s.submit(spec, Existing::Skip)],
                Err(e) => {
                    s.copying = Copying::Ended {
                        state: JobState::Failed,
                        text: e.clone(),
                        folder: String::new(),
                    };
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
            let (state, notice) = match r.outcome {
                Outcome::Done => (JobState::Done, "Disc copy finished".to_string()),
                Outcome::Cancelled => (JobState::Cancelled, "Disc copy cancelled".to_string()),
                Outcome::Failed(e) => (JobState::Failed, e),
            };
            // a finished copy says what it did with its files
            let summary = r
                .data
                .as_ref()
                .filter(|_| state == JobState::Done)
                .and_then(|d| Summary::deserialize(d).ok());
            s.copying = Copying::Ended {
                state,
                text: summary.map_or_else(|| notice.clone(), |s| s.text()),
                folder: r.out_dir,
            };
            vec![Effect::Notice(notice)]
        }
        Reply::Play(news) => {
            let Some(p) = s.playing.as_mut().filter(|p| p.request == news.request) else {
                return vec![];
            };
            match news.state {
                PlayState::Playing => {
                    p.started = true;
                    vec![]
                }
                PlayState::Ended => {
                    s.playing = None;
                    vec![]
                }
                PlayState::Failed(e) => {
                    s.playing = None;
                    vec![Effect::Notice(format!("Could not play the track: {e}"))]
                }
            }
        }
    }
}

/// The area belongs to the chosen one.
fn is_shown(a: &AreaInfo, chosen: Option<AreaChoice>) -> bool {
    chosen == Some(AreaChoice::Both) || chosen == Some(a.area)
}

/// Listening knows no speakers but the front two.
fn has_sound(a: &AreaInfo) -> bool {
    a.channels <= 2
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
    /// The button to listen to it; `None` in a build without sound and in an area that is not mono or stereo.
    pub play: Option<PlayView>,
}

/// The one button that plays a track and stops it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PlayView {
    /// Pressing it sends `Intent::Stop`, else `Intent::Play`.
    pub playing: bool,
    pub enabled: bool,
    /// On the button.
    pub button: &'static str,
    /// The button's name where the row is not seen: `Play track 2: Finale`.
    pub label: String,
    /// `Starting…` or `Playing`, beside the track; else empty.
    pub status: &'static str,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct AreaView {
    pub area: AreaChoice,
    pub name: &'static str,
    pub tracks: Vec<TrackView>,
    /// `12 tracks`
    pub count: String,
    pub length: String,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DiscView {
    /// From MusicBrainz when the disc was found there, else the disc's own.
    pub title: String,
    /// Empty when nobody is named, or only the title is repeated.
    pub artist: String,
    /// The front cover as a `data:` URL, when one was found.
    pub cover: Option<String>,
    /// How the MusicBrainz lookup goes; empty when it is off.
    pub lookup: String,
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

/// A question that has to be answered before the page goes on.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PromptView {
    pub title: &'static str,
    pub text: String,
    pub hint: &'static str,
    /// Sent back with `Intent::AnswerExisting`. The selected one is the safe one.
    pub choices: Vec<Choice<Existing>>,
    /// Sends `Intent::CancelCopy`.
    pub cancel: &'static str,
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
    /// Discs are looked up, and the words for that switch.
    pub lookup: bool,
    pub lookup_label: &'static str,
    pub out_dir: String,
    pub can_copy: bool,
    pub can_cancel: bool,
    /// Files are there already: what to do with them.
    pub prompt: Option<PromptView>,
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
        Copying::Idle | Copying::Asking { .. } => (None, None),
        Copying::Checking { .. } => {
            let checking = ProgressView {
                pct: None,
                label: "Checking…".into(),
                message: String::new(),
            };
            (Some(checking), None)
        }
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
        disc: slot.loaded.as_ref().map(|l| disc_view(l, s)),
        formats: choices(&[DsdContainer::Dsf, DsdContainer::Dff], Some(s.container), |c| match c {
            DsdContainer::Dsf => "DSF",
            DsdContainer::Dff => "DFF",
        }),
        lookup: s.lookup,
        lookup_label: "Look up names and cover art (MusicBrainz)",
        out_dir: s.out_dir.display().to_string(),
        can_copy: slot.loaded.is_some() && !s.copy_active(),
        can_cancel: s.copy_active()
            && !matches!(
                s.copying,
                Copying::Starting { cancel: true } | Copying::Running { cancel: true, .. }
            ),
        prompt: match &s.copying {
            Copying::Asking { found, .. } => Some(existing_prompt(found)),
            _ => None,
        },
        progress,
        result,
    }
}

/// The question that is asked before a job runs whose files are there already.
pub fn existing_prompt(c: &ExistingCheck) -> PromptView {
    let files = if c.total == 1 { "file" } else { "files" };
    let exist = if c.existing == 1 { "exists" } else { "exist" };
    let place = if c.folder.is_empty() {
        String::new()
    } else {
        format!(" in {}", c.folder)
    };
    PromptView {
        title: "Files already exist",
        text: format!("{} of {} {files} already {exist}{place}.", c.existing, c.total),
        hint: "Nothing is overwritten unless you choose Replace.",
        choices: choices(
            &[Existing::Skip, Existing::Replace, Existing::KeepBoth],
            Some(Existing::Skip),
            |e| match e {
                Existing::Skip => "Skip existing",
                Existing::Replace => "Replace",
                Existing::KeepBoth => "Keep both",
            },
        ),
        cancel: "Cancel",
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

/// How the lookup of a listed disc goes, in words. Without news it has just been asked for.
fn lookup_text(news: Option<&LookupInfo>) -> String {
    match news.map_or(LookupStatus::Running, |i| i.status) {
        LookupStatus::Running => "Looking up on MusicBrainz…".into(),
        LookupStatus::Matched => {
            let (title, artist, year) = news.map_or(("", "", ""), |i| (i.title.as_str(), i.artist.as_str(), i.year.as_str()));
            let names = [title, artist].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>();
            let year = if year.is_empty() { String::new() } else { format!(" ({year})") };
            format!("Matched: {}{year}", names.join(" · "))
        }
        LookupStatus::NoMatch => "No MusicBrainz match; using the disc's own text".into(),
        LookupStatus::Failed => "MusicBrainz did not answer (busy or offline); using the disc's own text".into(),
        LookupStatus::NoNetwork => {
            "This Flatpak has no network access, so names and cover art are not looked up; using the disc's own text".into()
        }
    }
}

fn disc_view(l: &Loaded, s: &State) -> DiscView {
    let d = &l.disc;
    let matched = l.lookup.as_ref().filter(|i| i.status == LookupStatus::Matched);
    // a release without a title does not hide the disc's own
    let (title, artist) = match matched {
        Some(m) if !m.title.is_empty() => (&m.title, &m.artist),
        _ => (&d.title, &d.artist),
    };
    let areas = d
        .areas
        .iter()
        .map(|a| format!("{} ({} ch, {})", area_label(a.area), a.channels, count(a.tracks.len())));
    let all = area_choices(d);
    DiscView {
        title: if title.is_empty() { "Untitled disc".into() } else { title.clone() },
        artist: if artist == title { String::new() } else { artist.clone() },
        cover: matched.and_then(|m| m.cover.clone()),
        lookup: if s.lookup { lookup_text(l.lookup.as_ref()) } else { String::new() },
        note: if matched.is_some() { String::new() } else { d.note.clone() },
        areas: if d.areas.is_empty() {
            "No areas".into()
        } else {
            areas.collect::<Vec<_>>().join(", ")
        },
        area_choices: if all.len() > 1 { choices(&all, l.area, area_label) } else { vec![] },
        shown: d.areas.iter().filter(|a| is_shown(a, l.area)).map(|a| area_view(a, s)).collect(),
    }
}

fn play_view(s: &State, area: AreaChoice, track: u32, title: &str) -> PlayView {
    let playing = s.playing.as_ref().filter(|p| (p.area, p.track) == (area, track));
    let button = if playing.is_some() { "Stop" } else { "Play" };
    PlayView {
        playing: playing.is_some(),
        enabled: s.can_play(area, track),
        button,
        label: format!("{button} track {track}: {title}"),
        status: playing.map_or("", |p| if p.started { "Playing" } else { "Starting…" }),
    }
}

fn area_view(a: &AreaInfo, s: &State) -> AreaView {
    let offered = s.listening && has_sound(a);
    AreaView {
        area: a.area,
        name: area_label(a.area),
        tracks: a
            .tracks
            .iter()
            .map(|t| {
                let title = if t.title.is_empty() {
                    format!("Track {}", t.number)
                } else {
                    t.title.clone()
                };
                TrackView {
                    number: t.number,
                    play: offered.then(|| play_view(s, a.area, t.number, &title)),
                    title,
                    length: min_sec(t.seconds),
                }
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
