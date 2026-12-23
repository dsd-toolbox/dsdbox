//! What the Upsample page shows and offers: the estimate, the closed lists, the limiter counts and the tags.

use dsd_toolbox_core::engine::tags::read_dsf_tags;
use dsd_toolbox_core::*;
use dsd_upsample::testsignal::{write_dsd, write_wav, Sine};
use std::path::{Path, PathBuf};
use std::time::Duration;

const T: Duration = Duration::from_secs(300);

fn sine(level_db: f64, seconds: f64, channels: u16) -> Sine {
    Sine {
        freq: 1000,
        level_db,
        seconds,
        channels,
    }
}

fn upsample(input: PathBuf, out_dir: &Path) -> UpsampleSpec {
    UpsampleSpec {
        input,
        out_dir: out_dir.into(),
        mult: 128,
        container: DsdContainer::Dsf,
        existing: Existing::Skip,
        low_pass: LowPass::Auto,
        gain_db: UPSAMPLE_GAIN_DB,
        order: UPSAMPLE_ORDER,
    }
}

fn convert(input: PathBuf, out_dir: &Path, format: PcmFormat) -> ConvertSpec {
    ConvertSpec {
        input,
        out_dir: out_dir.into(),
        rate_hz: 176_400,
        format,
        bits: 24,
        existing: Existing::Skip,
        low_pass: LowPass::Auto,
        gain_db: 0,
    }
}

fn run(spec: JobSpec) -> JobResult {
    let (core, _rx) = Core::new();
    let id = core.submit(spec);
    core.wait(id, T).unwrap();
    core.results().pop().unwrap()
}

fn done(spec: JobSpec) -> JobResult {
    let r = run(spec);
    assert_eq!(r.outcome, Outcome::Done, "{}", r.detail);
    r
}

fn count(r: &JobResult, key: &str) -> u64 {
    r.data.as_ref().unwrap()[key]
        .as_u64()
        .unwrap_or_else(|| panic!("no {key} in {:?}", r.data))
}

#[test]
fn the_estimated_size_is_the_size_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let dsd = dir.path().join("six.dsf");
    write_dsd(&dsd, 64, &sine(-6.0, 1.0, 6)).unwrap();
    let wav = dir.path().join("pcm.wav");
    write_wav(&wav, 48_000, dsd_upsample::dsd2pcm::wav::WavFormat::I24, &sine(-6.0, 1.0, 2)).unwrap();
    let out = dir.path().join("out");
    let (core, _rx) = Core::new();
    for spec in [
        JobSpec::Upsample(upsample(dsd.clone(), &out)),
        JobSpec::Upsample(UpsampleSpec {
            container: DsdContainer::Dff,
            mult: 256,
            ..upsample(wav, &out)
        }),
        JobSpec::Convert(convert(dsd, &out, PcmFormat::Wav)),
    ] {
        let e = core.estimate(std::slice::from_ref(&spec));
        assert!(e.files[0].known && e.fits && !e.large, "{e:?}");
        assert!(e.seconds > 0.0 && e.free.unwrap() > 0, "{e:?}");
        let r = done(spec.clone());
        let real = std::fs::metadata(&r.output).unwrap().len();
        // the estimate leaves up to 64 kB for headers and padding, and is never below the real size
        assert!(
            e.bytes >= real && e.bytes - real <= 128 * 1024,
            "{} for {real}: {}",
            e.bytes,
            r.output
        );
        // a file that would be skipped takes nothing
        assert_eq!(core.estimate(&[spec]).bytes, 0);
    }
}

#[test]
fn an_unreadable_input_has_no_estimate() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("x.dsf");
    std::fs::write(&bad, b"not a dsf").unwrap();
    let (core, _rx) = Core::new();
    let e = core.estimate(&[JobSpec::Upsample(upsample(bad, dir.path()))]);
    assert!(!e.files[0].known && e.bytes == 0 && e.fits);
}

#[test]
fn loud_input_is_counted_and_the_recommended_gain_limits_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let loud = dir.path().join("loud.dsf");
    write_dsd(&loud, 64, &sine(3.1, 0.5, 2)).unwrap();
    let out = dir.path().join("out");
    let spec = |gain_db, existing| {
        JobSpec::Upsample(UpsampleSpec {
            gain_db,
            existing,
            ..upsample(loud.clone(), &out)
        })
    };
    let r = done(spec(UPSAMPLE_GAIN_DB, Existing::Skip));
    assert_eq!((count(&r, "limited"), count(&r, "clipped")), (0, 0), "{}", r.detail);
    let r = done(spec(0, Existing::Replace));
    assert!(count(&r, "limited") > 0, "{}", r.detail);
    // the summary of the files is still there
    assert_eq!(count(&r, "replaced"), 1);
}

#[test]
fn the_choices_are_closed_lists() {
    let dir = tempfile::tempdir().unwrap();
    let dsd = dir.path().join("a.dsf");
    write_dsd(&dsd, 64, &sine(-6.0, 0.3, 2)).unwrap();
    let out = dir.path().join("out");
    let up = upsample(dsd.clone(), &out);
    let pcm = convert(dsd, &out, PcmFormat::Flac);
    for (spec, why) in [
        (JobSpec::Upsample(UpsampleSpec { gain_db: 12, ..up.clone() }), "gain"),
        (JobSpec::Upsample(UpsampleSpec { order: 8, ..up.clone() }), "order 8"),
        (
            JobSpec::Convert(ConvertSpec {
                gain_db: -6,
                ..pcm.clone()
            }),
            "gain",
        ),
        (
            JobSpec::Convert(ConvertSpec {
                rate_hz: 88_200,
                low_pass: LowPass::Wide,
                ..pcm.clone()
            }),
            "wide",
        ),
    ] {
        let r = run(spec);
        assert!(
            matches!(&r.outcome, Outcome::Failed(m) if m.contains(why)),
            "{why}: {:?}",
            r.outcome
        );
    }
    assert!(!out.exists() || std::fs::read_dir(&out).unwrap().next().is_none());
    // every other choice runs
    for (order, low_pass, gain_db) in [(5, LowPass::Low, -3), (6, LowPass::Standard, 0), (7, LowPass::Wide, -6)] {
        done(JobSpec::Upsample(UpsampleSpec {
            order,
            low_pass,
            gain_db,
            existing: Existing::Replace,
            ..up.clone()
        }));
    }
    done(JobSpec::Convert(ConvertSpec {
        low_pass: LowPass::Wide,
        gain_db: 6,
        ..pcm
    }));
}

#[test]
fn specs_without_the_new_settings_keep_the_defaults() {
    let s: JobSpec = serde_json::from_str(r#"{"kind":"upsample","input":"a.dsf","out_dir":"o","mult":128}"#).unwrap();
    let JobSpec::Upsample(s) = s else { panic!() };
    assert_eq!((s.gain_db, s.order, s.low_pass), (-6, 6, LowPass::Auto));
    let s: JobSpec = serde_json::from_str(r#"{"kind":"convert","input":"a.dsf","out_dir":"o","rate_hz":88200}"#).unwrap();
    let JobSpec::Convert(s) = s else { panic!() };
    assert_eq!((s.gain_db, s.low_pass), (0, LowPass::Auto));
}

#[test]
fn tags_of_a_flac_reach_the_dsf() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    write_wav(&wav, 88_200, dsd_upsample::dsd2pcm::wav::WavFormat::I24, &sine(-6.0, 0.3, 2)).unwrap();
    let flac = dir.path().join("a.flac");
    let tags = Tags {
        title: Some("Test Title".into()),
        artist: Some("Test Artist".into()),
        album: Some("Test Album".into()),
        cover: None,
    };
    let (ctx, _) = Ctx::detached();
    engine::convert::encode(&wav, &flac, PcmFormat::Flac, 24, &tags, &ctx, "").unwrap();
    let r = done(JobSpec::Upsample(upsample(flac, dir.path())));
    assert_eq!(read_dsf_tags(Path::new(&r.output)), tags);
    // a WAV has none, and that is no error
    let r = done(JobSpec::Upsample(upsample(wav, &dir.path().join("w"))));
    assert!(read_dsf_tags(Path::new(&r.output)).is_empty());
}
