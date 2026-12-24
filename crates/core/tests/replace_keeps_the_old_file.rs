//! "Replace" touches the file that is there only once the new one is complete: a job that is cancelled or fails
//! leaves the old file as it was, and no temporary file beside it. "Skip" and "Keep both" never replace a file, also
//! not one that appears while the job runs.
//!
//! The engines are called directly, with a context that cancels at a known message, so nothing depends on timing.

use dsdbox_core::engine::{convert, upsample};
use dsdbox_core::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const OLD: &[u8] = b"the user's old file";
/// Every output of Convert.
const OUTPUTS: [(PcmFormat, u32); 9] = [
    (PcmFormat::Wav, 24),
    (PcmFormat::Wav, 16),
    (PcmFormat::Flac, 24),
    (PcmFormat::Flac, 16),
    (PcmFormat::OggFlac, 24),
    (PcmFormat::OggFlac, 16),
    (PcmFormat::Aiff, 24),
    (PcmFormat::Aiff, 16),
    (PcmFormat::Alac, 16),
];

fn dsf() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/test-stereo-dsd64-1khz.dsf")
}

fn convert_spec(input: PathBuf, out_dir: &Path, format: PcmFormat, bits: u32) -> ConvertSpec {
    ConvertSpec {
        input,
        out_dir: out_dir.into(),
        rate_hz: 88_200,
        format,
        bits,
        existing: Existing::Replace,
        low_pass: LowPass::Auto,
        gain_db: 0,
    }
}

fn upsample_spec(input: PathBuf, out_dir: &Path) -> UpsampleSpec {
    UpsampleSpec {
        input,
        out_dir: out_dir.into(),
        mult: 128,
        container: DsdContainer::Dsf,
        existing: Existing::Replace,
        low_pass: LowPass::Auto,
        gain_db: UPSAMPLE_GAIN_DB,
        order: UPSAMPLE_ORDER,
    }
}

/// A context whose job is cancelled by the first message that starts with `at`.
fn cancelled_at(at: &'static str) -> Ctx {
    let flag = Arc::new(AtomicBool::new(false));
    let set = Arc::clone(&flag);
    Ctx::new(flag, move |_, msg| {
        if msg.starts_with(at) {
            set.store(true, Ordering::Relaxed);
        }
    })
}

fn names(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect()
}

/// The folder holds the old file, unchanged, and nothing else.
fn only_the_old_file(out: &Path, what: &str) {
    assert_eq!(names(out.parent().unwrap()), [out], "{what}");
    assert_eq!(std::fs::read(out).unwrap(), OLD, "{what}");
}

/// An AIFF file, which Upsample decodes to a temporary WAV first.
fn aiff(dir: &Path) -> PathBuf {
    let spec = convert_spec(dsf(), dir, PcmFormat::Aiff, 24);
    convert::run(&spec, &Ctx::detached().0).unwrap().outputs.remove(0)
}

#[test]
fn a_cancelled_conversion_keeps_the_old_file() {
    for (format, bits) in OUTPUTS {
        let dir = tempfile::tempdir().unwrap();
        let spec = convert_spec(dsf(), dir.path(), format, bits);
        let out = convert::output_path(&spec);
        std::fs::write(&out, OLD).unwrap();
        let r = convert::run(&spec, &cancelled_at("Converting"));
        assert!(matches!(r, Err(EngineError::Cancelled)), "{format:?} {bits}: {r:?}");
        only_the_old_file(&out, &format!("{format:?} {bits}"));
    }
}

#[test]
fn a_conversion_cancelled_while_it_writes_the_final_format_keeps_the_old_file() {
    let src = tempfile::tempdir().unwrap();
    let wav = convert_spec(dsf(), src.path(), PcmFormat::Wav, 24);
    let wav = convert::run(&wav, &Ctx::detached().0).unwrap().outputs.remove(0);
    for (format, bits) in OUTPUTS {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join(format!("a.{}", format.ext()));
        std::fs::write(&out, OLD).unwrap();
        let (ctx, cancel) = Ctx::detached();
        cancel.store(true, Ordering::Relaxed);
        let r = convert::encode(&wav, &out, format, bits, &Tags::default(), &ctx, "Writing");
        assert!(matches!(r, Err(EngineError::Cancelled)), "{format:?} {bits}: {r:?}");
        only_the_old_file(&out, &format!("{format:?} {bits}"));
    }
}

#[test]
fn a_cancelled_upsampling_keeps_the_old_file() {
    let src = tempfile::tempdir().unwrap();
    let aiff = aiff(src.path());
    for (input, at) in [(dsf(), "Upsampling"), (aiff.clone(), "Unpacking"), (aiff, "Upsampling")] {
        let what = format!("{} at {at}", input.display());
        let dir = tempfile::tempdir().unwrap();
        let spec = upsample_spec(input, dir.path());
        let out = upsample::output_path(&spec);
        std::fs::write(&out, OLD).unwrap();
        let r = upsample::run(&spec, &cancelled_at(at));
        assert!(matches!(r, Err(EngineError::Cancelled)), "{what}: {r:?}");
        only_the_old_file(&out, &what);
    }
}

#[test]
fn an_unreadable_input_keeps_the_old_file() {
    let src = tempfile::tempdir().unwrap();
    for ext in ["dsf", "aiff"] {
        let bad = src.path().join(format!("bad.{ext}"));
        std::fs::write(&bad, b"not audio").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let spec = upsample_spec(bad.clone(), dir.path());
        let out = upsample::output_path(&spec);
        std::fs::write(&out, OLD).unwrap();
        let r = upsample::run(&spec, &Ctx::detached().0);
        assert!(matches!(r, Err(EngineError::Failed(_))), "{ext}: {r:?}");
        only_the_old_file(&out, ext);
    }
    for (format, bits) in OUTPUTS {
        let dir = tempfile::tempdir().unwrap();
        let spec = convert_spec(src.path().join("bad.dsf"), dir.path(), format, bits);
        let out = convert::output_path(&spec);
        std::fs::write(&out, OLD).unwrap();
        let r = convert::run(&spec, &Ctx::detached().0);
        assert!(matches!(r, Err(EngineError::Failed(_))), "{format:?} {bits}: {r:?}");
        only_the_old_file(&out, &format!("{format:?} {bits}"));
    }
}

/// The new file is complete but cannot take the old one's place. A folder of that name stands in for it here; on
/// Windows a file that another program has open does the same.
#[test]
fn an_output_that_cannot_be_replaced_leaves_no_temporary_file() {
    let blocked = |out: &Path| {
        std::fs::create_dir(out).unwrap();
        std::fs::write(out.join("inside"), OLD).unwrap();
    };
    for (format, bits) in OUTPUTS {
        let dir = tempfile::tempdir().unwrap();
        let spec = convert_spec(dsf(), dir.path(), format, bits);
        let out = convert::output_path(&spec);
        blocked(&out);
        let r = convert::run(&spec, &Ctx::detached().0);
        assert!(matches!(r, Err(EngineError::Failed(_))), "{format:?} {bits}: {r:?}");
        assert_eq!(names(dir.path()), [out.as_path()], "{format:?} {bits}");
        only_the_old_file(&out.join("inside"), "the folder");
    }
    let src = tempfile::tempdir().unwrap();
    for input in [dsf(), aiff(src.path())] {
        let dir = tempfile::tempdir().unwrap();
        let spec = upsample_spec(input.clone(), dir.path());
        let out = upsample::output_path(&spec);
        blocked(&out);
        let r = upsample::run(&spec, &Ctx::detached().0);
        assert!(matches!(r, Err(EngineError::Failed(_))), "{input:?}: {r:?}");
        assert_eq!(names(dir.path()), [out.as_path()], "{input:?}");
        only_the_old_file(&out.join("inside"), "the folder");
    }
}

/// A context that puts the user's file at `out` with the first message that starts with `at`: after the engine has
/// looked for a file of that name.
fn appears_at(at: &'static str, out: &Path) -> Ctx {
    let out = out.to_path_buf();
    Ctx::new(Arc::default(), move |_, msg| {
        if msg.starts_with(at) && !out.exists() {
            std::fs::write(&out, OLD).unwrap();
        }
    })
}

#[test]
fn a_file_that_appears_while_the_job_runs_is_replaced_only_by_replace() {
    let src = tempfile::tempdir().unwrap();
    let aiff = aiff(src.path());
    for existing in [Existing::Skip, Existing::KeepBoth, Existing::Replace] {
        let check = |r: Result<EngineOutput, EngineError>, out: &Path, what: &str| {
            let what = format!("{what} {existing:?}: {r:?}");
            if existing == Existing::Replace {
                assert!(r.is_ok(), "{what}");
                assert_eq!(names(out.parent().unwrap()), [out], "{what}");
                assert_ne!(std::fs::read(out).unwrap(), OLD, "{what}");
            } else {
                assert!(matches!(r, Err(EngineError::Failed(_))), "{what}");
                only_the_old_file(out, &what);
            }
        };
        for (format, bits) in OUTPUTS {
            let dir = tempfile::tempdir().unwrap();
            let mut spec = convert_spec(dsf(), dir.path(), format, bits);
            spec.existing = existing;
            let out = convert::output_path(&spec);
            let r = convert::run(&spec, &appears_at("Converting", &out));
            check(r, &out, &format!("{format:?} {bits}"));
        }
        for input in [dsf(), aiff.clone()] {
            let dir = tempfile::tempdir().unwrap();
            let mut spec = upsample_spec(input.clone(), dir.path());
            spec.existing = existing;
            let out = upsample::output_path(&spec);
            let r = upsample::run(&spec, &appears_at("Upsampling", &out));
            check(r, &out, &input.display().to_string());
        }
    }
}

/// An input that is a link to the very file the job would replace.
#[cfg(unix)]
#[test]
fn an_output_that_is_the_input_is_refused() {
    let src = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let link = src.path().join("song.aiff");
    let spec = upsample_spec(link.clone(), dir.path());
    let out = upsample::output_path(&spec);
    std::fs::copy(aiff(src.path()), &out).unwrap();
    std::os::unix::fs::symlink(&out, &link).unwrap();
    let before = std::fs::read(&out).unwrap();
    let r = upsample::run(&spec, &Ctx::detached().0);
    assert!(
        matches!(&r, Err(EngineError::Failed(m)) if m.contains("is the input file")),
        "{r:?}"
    );
    assert_eq!(names(dir.path()), [out.as_path()]);
    assert_eq!(std::fs::read(&out).unwrap(), before);
}
