//! The kept runs: what is saved, what comes back, and that nothing goes away unasked.

use dsdbox_core::*;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn job(n: u64) -> (Job, JobResult) {
    let spec = JobSpec::Analyse(AnalyseSpec {
        input: format!("/in/{n}.dsf").into(),
        out_dir: "/out".into(),
        spectrum: false,
    });
    let job = Job {
        id: n,
        kind: spec.kind(),
        name: format!("{n}.dsf"),
        input: spec.input_label(),
        preset: spec.preset_label(),
        spec,
        state: JobState::Done,
        pct: 100.0,
        message: String::new(),
        elapsed_ms: 5,
        left: String::new(),
    };
    let result = JobResult {
        id: n,
        kind: job.kind,
        name: job.name.clone(),
        input: job.input.clone(),
        preset: job.preset.clone(),
        output: "/out/x".into(),
        outputs: vec!["/out/x".into()],
        out_dir: "/out".into(),
        duration_ms: 5,
        outcome: if n.is_multiple_of(2) {
            Outcome::Failed("bad".into())
        } else {
            Outcome::Done
        },
        detail: String::new(),
        data: Some(serde_json::json!({"peak": -1.5, "n": n})),
    };
    (job, result)
}

fn filled(file: &Path, runs: u64) -> RunHistory {
    let h = RunHistory::open(file.into());
    for n in 1..=runs {
        let (j, r) = job(n);
        h.add(&j, &r);
    }
    h
}

fn ids(h: &RunHistory) -> Vec<u64> {
    h.list().runs.iter().map(|r| r.id).collect()
}

#[test]
fn runs_names_and_choices_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("new folder").join("runs.jsonl");
    let h = filled(&file, 3);
    assert_eq!(h.rename(2, "  My\u{202e} \n album ").unwrap(), "My album");
    h.set_keep(200).unwrap();
    h.set_welcomed().unwrap();
    let (j, r) = job(4);
    h.add(&j, &r); // added after the file was written anew

    let h = RunHistory::open(file.clone());
    let l = h.list();
    assert_eq!(ids(&h), [4, 3, 2, 1]);
    assert_eq!((l.keep, l.welcomed, l.over, l.problem.as_str()), (200, true, 0, ""));
    assert_eq!(l.runs[2].name, "My album");
    assert_eq!(l.runs[2].result.outcome, Outcome::Failed("bad".into()));
    assert_eq!(l.runs[1].result.outcome, Outcome::Done);
    assert!(l.runs.iter().all(|r| r.result.data.is_none() && r.ended > 1_700_000_000));
    let full = h.get(3).unwrap();
    assert_eq!(full.result.data.unwrap()["peak"], -1.5);
    assert!(matches!(full.spec, JobSpec::Analyse(s) if s.input == Path::new("/in/3.dsf")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn nothing_above_the_limit_goes_before_the_user_agrees() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("runs.jsonl");
    let h = filled(&file, 54);
    h.rename(1, "keep me").unwrap();
    let l = RunHistory::open(file.clone()).list();
    assert_eq!((l.keep, l.runs.len(), l.over), (50, 54, 3));
    assert!(l.over_text.starts_with("There are 3 more runs") && l.over_text.contains("Nothing is removed"));

    // a run that finished after the question was asked is not part of the answer
    let (j, r) = job(55);
    h.add(&j, &r);
    assert_eq!(h.remove_oldest(3).unwrap(), 3);
    let left = ids(&h);
    assert!(left.contains(&1) && !left.contains(&2) && !left.contains(&4) && left.contains(&5));
    assert_eq!(h.list().over, 1);
    assert_eq!(h.remove_oldest(1000).unwrap(), 1);
    assert_eq!(RunHistory::open(file).list().runs.len(), 51);

    h.set_keep(0).unwrap();
    assert_eq!((h.list().over, h.remove_oldest(10).unwrap()), (0, 0));
    assert!(h.set_keep(7).is_err());
}

#[test]
fn a_removed_run_is_gone_and_its_number_is_not_used_again() {
    let dir = tempfile::tempdir().unwrap();
    let h = filled(&dir.path().join("runs.jsonl"), 2);
    h.remove(2).unwrap();
    for gone in [h.remove(2), h.rename(2, "x").map(drop), h.get(2).map(drop)] {
        assert!(gone.unwrap_err().contains("not in the list any more"));
    }
    let (j, r) = job(3);
    h.add(&j, &r);
    assert_eq!(ids(&h), [3, 1]);
}

#[test]
fn half_a_line_and_lines_of_a_newer_version_do_no_harm() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("runs.jsonl");
    drop(filled(&file, 2));
    let mut b = std::fs::read(&file).unwrap();
    b.extend_from_slice(b"{\"new\":\"line\"}\n\xff\xfe\n{\"id\":3,\"na");
    std::fs::write(&file, &b).unwrap();

    let h = RunHistory::open(file.clone());
    assert_eq!(ids(&h), [2, 1]);
    let (j, r) = job(3);
    h.add(&j, &r);
    assert_eq!(ids(&RunHistory::open(file.clone())), [3, 2, 1]);
    let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
    assert!(text.contains("{\"new\":\"line\"}\n"), "{text}");
}

#[test]
fn a_list_that_cannot_be_read_or_saved_says_so_and_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    // a folder in place of the file cannot be read as one
    let file = dir.path().join("runs.jsonl");
    std::fs::create_dir(&file).unwrap();
    let h = filled(&file, 2);
    let l = h.list();
    assert_eq!(l.runs.len(), 2);
    assert!(l.problem.contains("only until you quit"), "{}", l.problem);
    h.rename(l.runs[1].id, "still works").unwrap();
    h.remove(l.runs[0].id).unwrap();
    assert!(h.list().problem.contains("only until you quit"));

    // once it can be read again, the next run takes the unsaved one along
    std::fs::remove_dir(&file).unwrap();
    let (j, r) = job(3);
    h.add(&j, &r);
    assert_eq!(h.list().problem, "");
    let l = RunHistory::open(file).list();
    assert_eq!(l.runs.iter().map(|r| r.id).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(l.runs[1].name, "still works");

    let blocked = dir.path().join("a file");
    std::fs::write(&blocked, "x").unwrap();
    let h = filled(&blocked.join("runs.jsonl"), 1);
    assert_eq!(h.list().runs.len(), 1);
    assert!(!h.list().problem.is_empty());
}

#[test]
fn two_programs_at_once_lose_no_run_and_give_no_number_twice() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("runs.jsonl");
    let (a, b) = (RunHistory::open(file.clone()), RunHistory::open(file.clone()));
    let add = |h: &RunHistory, n| {
        let (j, r) = job(n);
        h.add(&j, &r);
    };
    add(&a, 1);
    add(&b, 2);
    add(&a, 3);
    assert_eq!((ids(&a), ids(&b)), (vec![3, 2, 1], vec![3, 2, 1]));
    // each one changes a run the other has added
    a.rename(2, "from a").unwrap();
    b.remove(3).unwrap();
    b.set_keep(200).unwrap();
    assert_eq!(a.list().keep, 200);
    assert_eq!(a.get(2).unwrap().name, "from a");
    assert!(a.rename(3, "x").unwrap_err().contains("not in the list any more"));
    // a program that starts now has never seen run 3, and does not use its number
    let c = RunHistory::open(file.clone());
    add(&c, 4);
    assert_eq!(ids(&a), [4, 2, 1]);

    // both at the same moment
    std::thread::scope(|s| {
        for h in [&a, &b] {
            s.spawn(move || {
                for n in 0..25 {
                    let (j, r) = job(n);
                    h.add(&j, &r);
                    let newest = h.list().runs[0].id;
                    h.rename(newest, "seen").unwrap();
                }
            });
        }
    });
    let mut all = ids(&RunHistory::open(file));
    assert_eq!(all.len(), 53);
    all.dedup();
    assert_eq!(all.len(), 53);
    assert_eq!(a.list().problem, "");
}

#[test]
fn a_list_in_memory_works_the_same() {
    let h = RunHistory::in_memory();
    for n in 1..=3 {
        let (j, r) = job(n);
        h.add(&j, &r);
    }
    h.rename(2, "two").unwrap();
    h.remove(3).unwrap();
    assert_eq!((ids(&h), h.list().problem), (vec![2, 1], String::new()));
    assert_eq!(h.get(2).unwrap().name, "two");
}

#[test]
fn a_finished_job_is_in_the_list_when_its_event_comes_and_can_run_again() {
    let dir = tempfile::tempdir().unwrap();
    let signal = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/test-stereo-dsd64-1khz.dsf");
    let h = Arc::new(RunHistory::open(dir.path().join("runs.jsonl")));
    let (core, rx) = Core::new();
    core.keep_runs(h.clone());
    let submit = |spec| {
        let id = core.submit(spec);
        core.wait(id, Duration::from_secs(300)).expect("the job ends")
    };
    submit(JobSpec::Analyse(AnalyseSpec {
        input: signal,
        out_dir: dir.path().join("out"),
        spectrum: false,
    }));
    rx.iter().find(|e| matches!(e, Event::Result(_))).unwrap();
    let first = h.get(1).unwrap();
    assert_eq!(first.result.outcome, Outcome::Done);
    assert!(first.result.data.is_some());

    let again = submit(first.spec);
    assert_eq!(again.state, JobState::Done, "{}", again.message);
    submit(JobSpec::Analyse(AnalyseSpec {
        input: dir.path().join("gone.wav"),
        out_dir: dir.path().join("out"),
        spectrum: false,
    }));
    rx.iter().filter(|e| matches!(e, Event::Result(_))).nth(1).unwrap();
    assert_eq!(ids(&h), [3, 2, 1]);
    let Outcome::Failed(m) = h.get(3).unwrap().result.outcome else {
        panic!("a missing file fails")
    };
    assert!(m.starts_with("A file or folder was not found."), "{m}");
}

#[test]
fn after_a_restart_the_second_of_two_inputs_with_one_name_replaces_its_own_file() {
    let dir = tempfile::tempdir().unwrap();
    let signal = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/test-stereo-dsd64-1khz.dsf");
    let out = dir.path().join("out");
    let runs = dir.path().join("runs.jsonl");
    let specs = ["Stereo", "Multichannel"].map(|album| {
        let input = dir.path().join(album).join("01.dsf");
        std::fs::create_dir_all(input.parent().unwrap()).unwrap();
        std::fs::copy(&signal, &input).unwrap();
        ConvertSpec {
            input,
            out_dir: out.clone(),
            rate_hz: 88_200,
            format: PcmFormat::Flac,
            bits: 24,
            existing: Existing::Skip,
            low_pass: Default::default(),
            gain_db: 0,
        }
    });
    let session = || {
        let (core, _rx) = Core::new();
        core.keep_runs(Arc::new(RunHistory::open(runs.clone())));
        core
    };
    let run = |core: &Core, spec: &ConvertSpec| {
        let id = core.submit(JobSpec::Convert(spec.clone()));
        let j = core.wait(id, Duration::from_secs(300)).expect("the job ends");
        assert_eq!(j.state, JobState::Done, "{}", j.message);
    };
    let core = session();
    specs.iter().for_each(|s| run(&core, s));
    // the run is kept just after the job ends
    let t0 = std::time::Instant::now();
    while RunHistory::open(runs.clone()).list().runs.len() < 2 {
        assert!(t0.elapsed() < Duration::from_secs(30), "both runs are kept");
        std::thread::sleep(Duration::from_millis(10));
    }
    let files = ["01-88200.flac", "01-88200 (2).flac"].map(|n| out.join(n));
    for f in &files {
        assert!(f.is_file(), "{}", f.display());
        std::fs::write(f, "old").unwrap();
    }

    let mut again = specs[1].clone();
    again.existing = Existing::Replace;
    run(&session(), &again);
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"old");
    assert!(std::fs::read(&files[1]).unwrap().starts_with(b"fLaC"));
}
