//! Drives the Copy a disc page the way a front end does: intents in, effects and the view out.

use dsdbox_app::copy::{update, view, Effect, Intent, Reply, RequestId, Source, SourceKind, State, ViewModel};
use dsdbox_core::{
    AreaChoice, AreaInfo, DiscInfo, DsdContainer, Existing, ExistingCheck, Job, JobKind, JobResult, JobSpec, JobState, LookupInfo,
    LookupStatus, Outcome, Summary, TrackInfo,
};
use std::path::PathBuf;

/// The page with a front end around it that only remembers.
struct App(Option<State>);

impl App {
    fn new() -> Self {
        App(Some(State::new("/music".into())))
    }
    fn send(&mut self, i: Intent) -> Vec<Effect> {
        let (state, effects) = update(self.0.take().unwrap(), i);
        self.0 = Some(state);
        effects
    }
    fn reply(&mut self, r: Reply) -> Vec<Effect> {
        self.send(Intent::Reply(r))
    }
    fn view(&self) -> ViewModel {
        view(self.0.as_ref().unwrap())
    }
    /// Loads an ISO and answers with `disc`.
    fn load(&mut self, disc: DiscInfo) {
        let (request, _) = probe(self.send(Intent::LoadIso("/discs/a.iso".into())));
        let source = looked_up(self.reply(Reply::Probed { request, result: Ok(disc) }));
        assert_eq!(source, Source::Iso("/discs/a.iso".into()));
    }
    /// Asks for a copy and answers that `existing` of its 12 files are there.
    fn check(&mut self, existing: usize) -> Vec<Effect> {
        let (request, _) = checked(self.send(Intent::Copy));
        self.reply(found(request, existing, 12))
    }
    /// Starts the copy, with no file in its way, as job 7.
    fn copy(&mut self) -> JobSpec {
        let spec = submitted(self.check(0));
        assert!(self.reply(Reply::Submitted(7)).is_empty());
        spec
    }
}

fn one(mut effects: Vec<Effect>) -> Effect {
    assert_eq!(effects.len(), 1, "{effects:?}");
    effects.remove(0)
}
fn probe(effects: Vec<Effect>) -> (RequestId, Source) {
    match one(effects) {
        Effect::Probe { request, source } => (request, source),
        e => panic!("{e:?}"),
    }
}
fn looked_up(effects: Vec<Effect>) -> Source {
    match one(effects) {
        Effect::Lookup(source) => source,
        e => panic!("{e:?}"),
    }
}
fn checked(effects: Vec<Effect>) -> (RequestId, JobSpec) {
    match one(effects) {
        Effect::CheckExisting { request, spec } => (request, spec),
        e => panic!("{e:?}"),
    }
}
fn submitted(effects: Vec<Effect>) -> JobSpec {
    match one(effects) {
        Effect::Submit(spec) => spec,
        e => panic!("{e:?}"),
    }
}
fn notice(effects: Vec<Effect>) -> String {
    match one(effects) {
        Effect::Notice(text) => text,
        e => panic!("{e:?}"),
    }
}

fn area(area: AreaChoice, channels: u32) -> AreaInfo {
    let t = |number, title: &str, seconds| TrackInfo {
        number,
        title: title.into(),
        seconds,
    };
    AreaInfo {
        area,
        channels,
        tracks: vec![t(1, "Opening", 245.4), t(2, "", 59.7)],
    }
}
fn disc(areas: Vec<AreaInfo>) -> DiscInfo {
    DiscInfo {
        title: "Test Album".into(),
        artist: "Example Quartet".into(),
        note: String::new(),
        areas,
    }
}
fn hybrid() -> DiscInfo {
    disc(vec![area(AreaChoice::Multichannel, 6), area(AreaChoice::Stereo, 2)])
}
fn found(request: RequestId, existing: usize, total: usize) -> Reply {
    Reply::Checked {
        request,
        result: Ok(ExistingCheck {
            total,
            existing,
            folder: "/music/Test Album".into(),
        }),
    }
}
fn news(key: &str, status: LookupStatus) -> Reply {
    let matched = status == LookupStatus::Matched;
    let text = |t: &str| if matched { t.to_string() } else { String::new() };
    Reply::Lookup(LookupInfo {
        key: key.into(),
        status,
        title: text("Real Title"),
        artist: text("Real Artist"),
        year: text("2003"),
        cover: matched.then(|| "data:image/jpeg;base64,AA==".into()),
    })
}
const ISO_KEY: &str = "iso:/discs/a.iso";
fn existing_of(spec: &JobSpec) -> Existing {
    match spec {
        JobSpec::DiscIso(s) => s.existing,
        JobSpec::DiscPs3(s) => s.existing,
        s => panic!("{s:?}"),
    }
}
fn connect(host: &str, port: &str) -> Intent {
    Intent::Connect {
        host: host.into(),
        port: port.into(),
    }
}
fn job(id: u64, spec: JobSpec, pct: f64) -> Job {
    Job {
        id,
        kind: spec.kind(),
        name: spec.input_label(),
        input: spec.input_label(),
        preset: spec.preset_label(),
        spec,
        state: JobState::Running,
        pct,
        message: "Track 1 of 2".into(),
        elapsed_ms: 10,
        left: "about 3 min left".into(),
    }
}
fn finished(id: u64, outcome: Outcome) -> Reply {
    Reply::Finished(JobResult {
        id,
        kind: JobKind::DiscIso,
        name: "a.iso".into(),
        input: "/discs/a.iso".into(),
        preset: "DSF".into(),
        output: "/music/Test Album".into(),
        outputs: vec![],
        out_dir: "/music/Test Album".into(),
        duration_ms: 1000,
        outcome,
        detail: String::new(),
        data: None,
    })
}
fn selected(v: &ViewModel) -> &'static str {
    let choices = &v.disc.as_ref().unwrap().area_choices;
    choices.iter().find(|c| c.selected).unwrap().label
}

#[test]
fn the_page_starts_empty() {
    let mut a = App::new();
    let v = a.view();
    assert_eq!((v.title, v.port.as_str(), v.out_dir.as_str()), ("Copy a disc", "2002", "/music"));
    assert_eq!(v.hint, "Choose an ISO to see the disc.");
    assert!(!v.can_copy && !v.can_cancel && !v.failed && !v.loading && v.disc.is_none());
    assert_eq!(notice(a.send(Intent::Copy)), "Choose an ISO or connect to a PS3 first");
    assert!(a.send(Intent::CancelCopy).is_empty());
    a.send(Intent::ChooseSource(SourceKind::Ps3));
    assert_eq!(a.view().hint, "Connect to the PS3 to list its disc.");
}

#[test]
fn an_iso_is_listed() {
    let mut a = App::new();
    let (request, source) = probe(a.send(Intent::LoadIso("/discs/a.iso".into())));
    assert_eq!(source, Source::Iso("/discs/a.iso".into()));
    let v = a.view();
    assert_eq!(
        (v.loading, v.hint.as_str(), v.iso_name.as_str()),
        (true, "Reading the disc…", "a.iso")
    );

    a.reply(Reply::Probed {
        request,
        result: Ok(hybrid()),
    });
    let v = a.view();
    assert!(v.can_copy && !v.loading && v.hint.is_empty());
    assert_eq!(selected(&v), "Stereo");
    let d = v.disc.unwrap();
    assert_eq!(d.areas, "Multichannel (6 ch, 2 tracks), Stereo (2 ch, 2 tracks)");
    assert_eq!(d.shown.len(), 1);
    assert_eq!((d.shown[0].name, d.shown[0].length.as_str()), ("Stereo", "5:05"));
    // a track without a title is named by its number, and 59.7 s is not 0:60
    let t = &d.shown[0].tracks[1];
    assert_eq!((t.title.as_str(), t.length.as_str()), ("Track 2", "1:00"));
}

#[test]
fn a_disc_that_cannot_be_read_says_why() {
    let mut a = App::new();
    let (request, _) = probe(a.send(Intent::LoadIso("/discs/a.iso".into())));
    let said = a.reply(Reply::Probed {
        request,
        result: Err("not an SACD".into()),
    });
    assert_eq!(notice(said), "not an SACD");
    let v = a.view();
    assert_eq!(
        (v.failed, v.hint.as_str(), v.can_copy),
        (true, "Could not read the disc: not an SACD", false)
    );
    // the other side of the page has nothing to do with it
    a.send(Intent::ChooseSource(SourceKind::Ps3));
    assert!(!a.view().failed);
}

#[test]
fn only_the_newest_listing_counts() {
    let mut a = App::new();
    let (old, _) = probe(a.send(Intent::LoadIso("/discs/a.iso".into())));
    let (new, _) = probe(a.send(Intent::LoadIso("/discs/b.iso".into())));
    a.reply(Reply::Probed {
        request: old,
        result: Ok(hybrid()),
    });
    assert!(a.view().loading && a.view().disc.is_none());
    a.reply(Reply::Probed {
        request: new,
        result: Ok(hybrid()),
    });
    match checked(a.send(Intent::Copy)).1 {
        JobSpec::DiscIso(s) => assert_eq!(s.iso, PathBuf::from("/discs/b.iso")),
        s => panic!("{s:?}"),
    }
}

#[test]
fn the_ps3_address_is_checked_before_it_is_used() {
    let mut a = App::new();
    for (host, port, why) in [
        ("  ", "2002", "Enter the PS3 address."),
        ("ps3", "0", "The port must be a number from 1 to 65535."),
        ("ps3", "70000", "The port must be a number from 1 to 65535."),
        (
            "http://ps3",
            "2002",
            "The PS3 address must be a plain host name or IP address, without a port, path or http://.",
        ),
    ] {
        assert!(a.send(connect(host, port)).is_empty(), "{host} {port}");
        assert_eq!((a.view().failed, a.view().hint.as_str()), (true, why));
    }
    let (_, source) = probe(a.send(connect(" ps3 ", " 2002 ")));
    assert_eq!(
        source,
        Source::Ps3 {
            host: "ps3".into(),
            port: 2002
        }
    );
    let v = a.view();
    assert_eq!((v.failed, v.hint.as_str(), v.host.as_str()), (false, "Connecting…", "ps3"));
}

#[test]
fn each_source_keeps_its_disc() {
    let mut a = App::new();
    a.load(hybrid());
    a.send(Intent::SetArea(AreaChoice::Both));
    let (request, _) = probe(a.send(connect("ps3", "2002")));
    assert!(!a.view().can_copy);
    // the user looks at the ISO again while the PS3 answers
    a.send(Intent::ChooseSource(SourceKind::Iso));
    a.reply(Reply::Probed {
        request,
        result: Ok(disc(vec![area(AreaChoice::Multichannel, 5)])),
    });
    assert_eq!(selected(&a.view()), "Both");
    a.send(Intent::ChooseSource(SourceKind::Ps3));
    match checked(a.send(Intent::Copy)).1 {
        JobSpec::DiscPs3(s) => assert_eq!((s.host.as_str(), s.port, s.area), ("ps3", 2002, Some(AreaChoice::Multichannel))),
        s => panic!("{s:?}"),
    }
}

#[test]
fn only_areas_of_the_disc_can_be_chosen() {
    let mut a = App::new();
    a.load(disc(vec![area(AreaChoice::Multichannel, 5)]));
    a.send(Intent::SetArea(AreaChoice::Stereo));
    a.send(Intent::SetArea(AreaChoice::Both));
    let d = a.view().disc.unwrap();
    assert!(d.area_choices.is_empty());
    assert_eq!(d.shown[0].name, "Multichannel");

    a.load(hybrid());
    a.send(Intent::SetArea(AreaChoice::Both));
    let v = a.view();
    assert_eq!(selected(&v), "Both");
    assert_eq!(v.disc.unwrap().shown.len(), 2);
}

#[test]
fn a_copy_from_start_to_finish() {
    let mut a = App::new();
    a.load(hybrid());
    a.send(Intent::SetFormat(DsdContainer::Dff));
    a.send(Intent::SetArea(AreaChoice::Multichannel));
    a.send(Intent::SetOutDir("/other".into()));
    let spec = a.copy();
    match &spec {
        JobSpec::DiscIso(s) => {
            assert_eq!((s.container, s.area), (DsdContainer::Dff, Some(AreaChoice::Multichannel)));
            assert_eq!((s.out_dir.clone(), s.existing), (PathBuf::from("/other"), Existing::Skip));
            assert!(s.tracks.is_empty() && s.lookup);
        }
        s => panic!("{s:?}"),
    }
    let v = a.view();
    assert!(!v.can_copy && v.can_cancel);
    let p = v.progress.unwrap();
    assert_eq!((p.pct, p.label.as_str()), (None, "Starting…"));
    assert!(a.send(Intent::Copy).is_empty(), "one copy at a time");

    a.reply(Reply::Job(job(8, spec.clone(), 90.0))); // another page's job
    assert_eq!(a.view().progress.unwrap().pct, None);
    a.reply(Reply::Job(job(7, spec, 41.6)));
    let p = a.view().progress.unwrap();
    assert_eq!((p.pct, p.label.as_str()), (Some(41.6), "42%"));
    assert_eq!(p.message, "Track 1 of 2: about 3 min left");

    assert!(a.reply(finished(8, Outcome::Done)).is_empty());
    assert_eq!(notice(a.reply(finished(7, Outcome::Done))), "Disc copy finished");
    let v = a.view();
    assert!(v.can_copy && !v.can_cancel && v.progress.is_none());
    let r = v.result.unwrap();
    assert_eq!((r.label, r.folder.as_str()), ("Done", "/music/Test Album"));
}

#[test]
fn a_failed_copy_can_be_started_again() {
    let mut a = App::new();
    a.load(hybrid());
    a.copy();
    assert_eq!(notice(a.reply(finished(7, Outcome::Failed("disk full".into())))), "disk full");
    let v = a.view();
    let r = v.result.unwrap();
    assert_eq!((r.state, r.text.as_str()), (JobState::Failed, "disk full"));
    assert!(v.can_copy);
    a.copy();
    assert!(a.view().result.is_none());
}

#[test]
fn a_copy_is_cancelled_once() {
    let mut a = App::new();
    a.load(hybrid());
    a.copy();
    assert!(matches!(one(a.send(Intent::CancelCopy)), Effect::Cancel(7)));
    assert!(a.send(Intent::CancelCopy).is_empty());
    let v = a.view();
    assert!(!v.can_cancel && !v.can_copy, "it runs until the engine says it has ended");
    assert_eq!(v.progress.unwrap().label, "Cancelling…");
    assert_eq!(notice(a.reply(finished(7, Outcome::Cancelled))), "Disc copy cancelled");
    assert_eq!(a.view().result.unwrap().state, JobState::Cancelled);
}

#[test]
fn a_cancel_before_the_job_has_an_id_is_not_lost() {
    let mut a = App::new();
    a.load(hybrid());
    submitted(a.check(0));
    assert!(a.send(Intent::CancelCopy).is_empty());
    assert!(matches!(one(a.reply(Reply::Submitted(7))), Effect::Cancel(7)));
}

#[test]
fn loading_another_disc_leaves_a_running_copy_alone() {
    let mut a = App::new();
    a.load(hybrid());
    a.copy();
    a.load(hybrid());
    let v = a.view();
    assert!(v.progress.is_some() && v.can_cancel && !v.can_copy);
    a.reply(finished(7, Outcome::Done));
    assert!(a.view().result.is_some());
    // but the result of the last disc goes when a new one is loaded
    a.load(hybrid());
    assert!(a.view().result.is_none());
}

#[test]
fn a_listed_disc_is_looked_up() {
    let mut a = App::new();
    a.load(DiscInfo {
        note: "The text was repaired.".into(),
        ..hybrid()
    });
    let d = a.view().disc.unwrap();
    assert_eq!((d.lookup.as_str(), d.title.as_str()), ("Looking up on MusicBrainz…", "Test Album"));
    assert!(a.view().can_copy, "the copy waits for the lookup, the user does not");
    a.reply(news(ISO_KEY, LookupStatus::Running));
    assert_eq!(a.view().disc.unwrap().lookup, "Looking up on MusicBrainz…");

    // another disc's news
    a.reply(news("iso:/discs/b.iso", LookupStatus::Matched));
    assert_eq!(a.view().disc.unwrap().title, "Test Album");

    a.reply(news(ISO_KEY, LookupStatus::Matched));
    let d = a.view().disc.unwrap();
    assert_eq!((d.title.as_str(), d.artist.as_str()), ("Real Title", "Real Artist"));
    assert_eq!(d.lookup, "Matched: Real Title · Real Artist (2003)");
    assert!(d.cover.is_some());
    assert!(d.note.is_empty(), "the note is about text that is not shown");
}

#[test]
fn a_disc_without_a_match_keeps_its_own_text() {
    for (status, words) in [
        (LookupStatus::NoMatch, "No MusicBrainz match"),
        (LookupStatus::Failed, "MusicBrainz did not answer"),
        (LookupStatus::NoNetwork, "This Flatpak has no network access"),
    ] {
        let mut a = App::new();
        a.load(DiscInfo {
            note: "The text was repaired.".into(),
            ..hybrid()
        });
        a.reply(news(ISO_KEY, status));
        let d = a.view().disc.unwrap();
        assert!(
            d.lookup.starts_with(words) && d.lookup.ends_with("using the disc's own text"),
            "{}",
            d.lookup
        );
        assert_eq!((d.title.as_str(), d.artist.as_str()), ("Test Album", "Example Quartet"));
        assert_eq!((d.note.as_str(), d.cover), ("The text was repaired.", None));
    }
}

#[test]
fn a_ps3_disc_is_looked_up_too() {
    let mut a = App::new();
    let (request, source) = probe(a.send(connect("ps3", "2002")));
    let said = a.reply(Reply::Probed {
        request,
        result: Ok(hybrid()),
    });
    assert_eq!(looked_up(said), source);
    a.reply(news("ps3:ps3:2002", LookupStatus::Matched));
    assert_eq!(a.view().disc.unwrap().title, "Real Title");
}

#[test]
fn the_lookup_can_be_turned_off() {
    let mut a = App::new();
    a.load(hybrid());
    a.reply(news(ISO_KEY, LookupStatus::Matched));
    assert!(a.send(Intent::SetLookup(true)).is_empty(), "it is on already");
    match one(a.send(Intent::SetLookup(false))) {
        Effect::CancelLookup(key) => assert_eq!(key, ISO_KEY),
        e => panic!("{e:?}"),
    }
    a.reply(news(ISO_KEY, LookupStatus::Matched)); // was on its way
    let v = a.view();
    let d = v.disc.unwrap();
    assert!(!v.lookup && d.lookup.is_empty());
    assert_eq!((d.title.as_str(), d.cover), ("Test Album", None));
    match checked(a.send(Intent::Copy)).1 {
        JobSpec::DiscIso(s) => assert!(!s.lookup),
        s => panic!("{s:?}"),
    }
    a.send(Intent::CancelCopy);

    assert_eq!(looked_up(a.send(Intent::SetLookup(true))), Source::Iso("/discs/a.iso".into()));
    // with the lookup off, a new disc is only listed
    a.send(Intent::SetLookup(false));
    let (request, _) = probe(a.send(Intent::LoadIso("/discs/b.iso".into())));
    let said = a.reply(Reply::Probed {
        request,
        result: Ok(hybrid()),
    });
    assert!(said.is_empty());
}

#[test]
fn existing_files_are_asked_about() {
    for (label, choice) in [
        ("Skip existing", Existing::Skip),
        ("Replace", Existing::Replace),
        ("Keep both", Existing::KeepBoth),
    ] {
        let mut a = App::new();
        a.load(hybrid());
        let (request, spec) = checked(a.send(Intent::Copy));
        assert_eq!(existing_of(&spec), Existing::Skip);
        let v = a.view();
        assert!(!v.can_copy && v.can_cancel && v.prompt.is_none());
        assert_eq!(v.progress.unwrap().label, "Checking…");
        assert!(a.send(Intent::AnswerExisting(choice)).is_empty(), "nothing was asked yet");

        assert!(a.reply(found(request, 3, 12)).is_empty(), "nothing starts before the answer");
        let v = a.view();
        assert!(!v.can_copy && v.progress.is_none());
        let p = v.prompt.unwrap();
        assert_eq!(p.text, "3 of 12 files already exist in /music/Test Album.");
        let labels: Vec<_> = p.choices.iter().map(|c| c.label).collect();
        assert_eq!(labels, ["Skip existing", "Replace", "Keep both"]);
        assert_eq!(
            p.choices.iter().filter(|c| c.selected).map(|c| c.value).collect::<Vec<_>>(),
            [Existing::Skip]
        );
        let value = p.choices.iter().find(|c| c.label == label).unwrap().value;
        assert_eq!(value, choice);

        // the question was about the copy as it was asked for
        a.send(Intent::SetFormat(DsdContainer::Dff));
        let spec = submitted(a.send(Intent::AnswerExisting(value)));
        assert_eq!(existing_of(&spec), choice);
        assert!(matches!(spec, JobSpec::DiscIso(s) if s.container == DsdContainer::Dsf));
        assert!(a.view().prompt.is_none());
        assert!(a.send(Intent::AnswerExisting(value)).is_empty(), "one answer, one copy");
    }
}

#[test]
fn the_question_counts_in_words() {
    for (existing, total, text) in [
        (1, 1, "1 of 1 file already exists in /music/Test Album."),
        (1, 12, "1 of 12 files already exists in /music/Test Album."),
    ] {
        let mut a = App::new();
        a.load(hybrid());
        let (request, _) = checked(a.send(Intent::Copy));
        a.reply(found(request, existing, total));
        assert_eq!(a.view().prompt.unwrap().text, text);
    }
}

#[test]
fn a_copy_can_be_dropped_before_it_starts() {
    let mut a = App::new();
    a.load(hybrid());
    // at the question
    a.check(3);
    assert!(a.view().can_cancel);
    assert!(a.send(Intent::CancelCopy).is_empty());
    assert!(a.view().prompt.is_none() && a.view().can_copy);
    // during the check: its answer comes too late, also for the next copy
    let (old, _) = checked(a.send(Intent::Copy));
    assert!(a.send(Intent::CancelCopy).is_empty());
    let (new, _) = checked(a.send(Intent::Copy));
    assert!(a.reply(found(old, 0, 12)).is_empty());
    assert_eq!(a.view().progress.unwrap().label, "Checking…");
    submitted(a.reply(found(new, 0, 12)));
}

#[test]
fn a_check_that_fails_starts_nothing() {
    let mut a = App::new();
    a.load(hybrid());
    let (request, _) = checked(a.send(Intent::Copy));
    let said = a.reply(Reply::Checked {
        request,
        result: Err("the ISO is gone".into()),
    });
    assert_eq!(notice(said), "the ISO is gone");
    let v = a.view();
    let r = v.result.unwrap();
    assert_eq!((r.state, r.text.as_str()), (JobState::Failed, "the ISO is gone"));
    assert!(v.can_copy);
}

#[test]
fn a_finished_copy_says_what_it_did() {
    let mut a = App::new();
    a.load(hybrid());
    a.copy();
    let Reply::Finished(mut r) = finished(7, Outcome::Done) else {
        unreachable!()
    };
    r.data = serde_json::to_value(Summary {
        written: 9,
        skipped: 3,
        ..Summary::default()
    })
    .ok();
    assert_eq!(notice(a.reply(Reply::Finished(r))), "Disc copy finished");
    assert_eq!(
        a.view().result.unwrap().text,
        "9 written, 3 skipped (already there), 0 replaced, 0 failed"
    );
}

#[test]
fn a_web_view_can_speak_json() {
    let i: Intent = serde_json::from_str(r#"{"type":"connect","data":{"host":"ps3","port":"2002"}}"#).unwrap();
    let mut a = App::new();
    let e = serde_json::to_value(one(a.send(i))).unwrap();
    assert_eq!(e["type"], "probe");
    assert_eq!(e["data"]["source"]["ps3"]["port"], 2002);
    assert!(matches!(
        serde_json::from_str::<Intent>(r#"{"type":"copy"}"#).unwrap(),
        Intent::Copy
    ));
    let v = serde_json::to_value(a.view()).unwrap();
    assert_eq!(v["sources"][1]["value"], "ps3");
}

/// The model decides, the front ends act: nothing in here touches a file, the network, a clock, a thread or a program.
#[test]
fn the_crate_does_no_io() {
    let sources = [
        ("lib.rs", include_str!("../src/lib.rs")),
        ("copy.rs", include_str!("../src/copy.rs")),
        ("library.rs", include_str!("../src/library.rs")),
    ];
    let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().count();
    assert_eq!(files, sources.len(), "add the new file to this list");
    let banned = [
        "std::fs",
        "std::io",
        "std::net",
        "std::process",
        "std::thread",
        "std::time",
        "std::env",
        ".exists()",
        ".metadata()",
        ".is_file()",
        ".is_dir()",
        "Core::",
        "println!",
    ];
    for (name, text) in sources {
        for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            for b in banned {
                assert!(!line.contains(b), "{name}: {b} in: {line}");
            }
        }
    }
}
