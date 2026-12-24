//! The Results page: the runs the core keeps (`dsdbox_core::history`), what the user can do with them, and their words.

use crate::engine::{Ev, JobId};
use dsdbox_app::copy::PromptView;
use dsdbox_core::{AreaChoice, Existing, JobSpec, LowPass, Outcome, Run, RunHistory, RunList};

/// What the page asks of the kept runs. The answer is one `Ev::Runs`.
#[derive(Clone, Debug)]
pub enum RunsCall {
    List,
    Rename(u64, String),
    Remove(u64),
    SetKeep(u32),
    /// As many of the oldest as the user agreed to.
    RemoveOldest(usize),
    /// The first-steps text has been shown.
    Welcomed,
}

impl RunsCall {
    /// Reads and writes the list of runs: not for the thread that draws.
    pub fn apply(self, h: &RunHistory) -> Ev {
        let said = match self {
            RunsCall::List => Ok(None),
            RunsCall::Rename(id, name) => h.rename(id, &name).map(|n| {
                Some(if n.is_empty() {
                    "Name taken away".to_string()
                } else {
                    format!("Named {n}")
                })
            }),
            RunsCall::Remove(id) => h.remove(id).map(|()| Some("Removed from the list".into())),
            RunsCall::SetKeep(n) => h.set_keep(n).map(|()| None),
            RunsCall::RemoveOldest(n) => h.remove_oldest(n).map(|n| Some(format!("{} removed from the list", some_runs(n)))),
            RunsCall::Welcomed => h.set_welcomed().map(|()| None),
        };
        Ev::Runs {
            said: said.unwrap_or_else(Some),
            list: h.list(),
        }
    }
}

/// A run that was started again from the page.
pub struct Again {
    pub job: JobId,
    pub title: String,
    pub pct: f64,
}

#[derive(Default)]
pub struct Runs {
    /// `None` until the first answer.
    pub list: Option<RunList>,
    pub sel: usize,
    /// Calls without an answer yet.
    pub waiting: usize,
    /// The run that is about to run again, while its files are looked for and the user is asked about them.
    pub asking: Option<(String, JobSpec)>,
    pub question: Option<PromptView>,
    pub again: Vec<Again>,
}

impl Runs {
    pub fn all(&self) -> &[Run] {
        self.list.as_ref().map_or(&[], |l| &l.runs)
    }
    pub fn selected(&self) -> Option<&Run> {
        self.all().get(self.sel)
    }
    pub fn select(&mut self, to: usize) {
        self.sel = to.min(self.all().len().saturating_sub(1));
    }
    /// Takes a new list. The mark stays on its run while the page is open (`stay`), else it goes to the newest.
    pub fn take(&mut self, list: RunList, stay: bool) {
        let id = self.selected().map(|r| r.id).filter(|_| stay);
        let found = id.map(|id| list.runs.iter().position(|r| r.id == id).unwrap_or(self.sel));
        self.list = Some(list);
        self.select(found.unwrap_or(0));
    }
    /// The next choice of how many runs to keep, round the end.
    pub fn next_keep(&mut self) -> Option<u32> {
        let l = self.list.as_mut()?;
        let i = l.choices.iter().position(|c| *c == l.keep).map_or(0, |i| i + 1);
        l.keep = *l.choices.get(i).or(l.choices.first())?;
        Some(l.keep)
    }
}

pub fn title(r: &Run) -> &str {
    if r.name.is_empty() {
        &r.result.name
    } else {
        &r.name
    }
}

pub fn some_runs(n: usize) -> String {
    format!("{n} {}", if n == 1 { "run" } else { "runs" })
}

pub fn oldest_runs(n: usize) -> String {
    match n {
        1 => "oldest run".into(),
        n => format!("{n} oldest runs"),
    }
}

pub fn keep_words(keep: u32) -> String {
    match keep {
        0 => "all of them".into(),
        n => format!("the last {n}"),
    }
}

/// The outcome in more than one word; empty when there is nothing to add.
pub fn why(r: &Run) -> &str {
    match &r.result.outcome {
        Outcome::Failed(e) => e,
        _ => &r.result.detail,
    }
}

/// The same job, with an answer to what happens to files that are there already.
pub fn with_existing(mut spec: JobSpec, e: Existing) -> JobSpec {
    match &mut spec {
        JobSpec::Convert(s) => s.existing = e,
        JobSpec::Upsample(s) => s.existing = e,
        JobSpec::DiscIso(s) => s.existing = e,
        JobSpec::DiscPs3(s) => s.existing = e,
        JobSpec::Measure(_) | JobSpec::Analyse(_) => {}
    }
    spec
}

/// How long something took: "12 s", "3 min 5 s", "2 h 10 min".
pub fn took(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, 0) => "under 1 s".into(),
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, 0, _) => format!("{h} h"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// How long ago, from seconds since 1970. A terminal program does not know the time zone for sure, so no clock time.
pub fn ago(ended: u64, now: u64) -> String {
    let s = now.saturating_sub(ended);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        86_400..172_800 => "1 day ago".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// The settings of a run, as (name, value).
pub fn settings(spec: &JobSpec) -> Vec<(&'static str, String)> {
    let db = |v: i32| format!("{v:+} dB").replace("+0", "0");
    let cutoff = |l: LowPass| {
        match l {
            LowPass::Auto => "recommended",
            LowPass::Low => "flat to 30 kHz",
            LowPass::Standard => "flat to 40 kHz",
            LowPass::Wide => "flat to 80 kHz",
        }
        .to_string()
    };
    let existing = |e: Existing| {
        let words = match e {
            Existing::Skip => "left alone",
            Existing::Replace => "replaced",
            Existing::KeepBoth => "kept, the new file gets a number",
        };
        ("Files there", words.to_string())
    };
    let disc = |area: Option<AreaChoice>, tracks: &[u32], lookup: bool| {
        let area = area.map(|a| match a {
            AreaChoice::Stereo => "Stereo",
            AreaChoice::Multichannel => "Multichannel",
            AreaChoice::Both => "Both",
        });
        let numbers: Vec<String> = tracks.iter().map(u32::to_string).collect();
        let tracks = if numbers.is_empty() { "all".into() } else { numbers.join(", ") };
        let mut out: Vec<(&'static str, String)> = area.into_iter().map(|a| ("Area", a.to_string())).collect();
        out.push(("Tracks", tracks));
        out.push(("Names looked up", if lookup { "yes" } else { "no" }.into()));
        out
    };
    let mut out = vec![("Settings", spec.preset_label())];
    match spec {
        JobSpec::Convert(s) => out.extend([("Cutoff", cutoff(s.low_pass)), ("Gain", db(s.gain_db)), existing(s.existing)]),
        JobSpec::Upsample(s) => out.extend([
            ("Noise shaping", format!("order {}", s.order)),
            ("Cutoff", cutoff(s.low_pass)),
            ("Gain", db(s.gain_db)),
            existing(s.existing),
        ]),
        JobSpec::DiscIso(s) => {
            out.extend(disc(s.area, &s.tracks, s.lookup));
            out.push(existing(s.existing));
        }
        JobSpec::DiscPs3(s) => {
            out.extend(disc(s.area, &s.tracks, s.lookup));
            out.push(existing(s.existing));
        }
        JobSpec::Measure(_) | JobSpec::Analyse(_) => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_words() {
        let words: Vec<String> = [400, 1000, 59_600, 65_000, 3_600_000, 7_800_000].map(took).into();
        assert_eq!(words, ["under 1 s", "1 s", "1 min", "1 min 5 s", "1 h", "2 h 10 min"]);
        let words: Vec<String> = [100, 40, 0].map(|t| ago(t, 100)).into();
        assert_eq!(words, ["just now", "1 min ago", "1 min ago"]);
        assert_eq!(ago(0, 7300), "2 h ago");
        assert_eq!(ago(0, 100_000), "1 day ago");
        assert_eq!(ago(0, 864_000), "10 days ago");
        assert_eq!(ago(100, 0), "just now", "a clock that was set back");
    }
}
