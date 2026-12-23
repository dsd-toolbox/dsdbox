//! The converter search with real processes. The stand-ins are shell scripts, so most of this file is for Unix.

use dsdbox_core::converters::probe_dsf;
use dsdbox_core::{ConvertSpec, Core, JobSpec, JobState, PcmFormat};
use std::time::Duration;

#[test]
fn the_probe_file_is_a_dsf_file_our_own_converter_reads() {
    let t = tempfile::tempdir().unwrap();
    let dsf = t.path().join("probe.dsf");
    std::fs::write(&dsf, probe_dsf()).unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        input: dsf,
        out_dir: t.path().join("out"),
        rate_hz: 88200,
        format: PcmFormat::Wav,
        bits: 24,
        existing: Default::default(),
        low_pass: Default::default(),
        gain_db: 0,
    }));
    let job = core.wait(id, Duration::from_secs(60)).expect("the conversion ends");
    assert_eq!(job.state, JobState::Done, "{}", job.message);
}

#[cfg(unix)]
mod unix {
    use dsdbox_core::converters::{search, Converter, Limits, Machine, Os, ReadsDsf, ThisMachine};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// This computer with one folder as its whole `PATH`.
    struct Only(PathBuf);

    impl Machine for Only {
        fn os(&self) -> Os {
            Os::Linux
        }
        fn env_dir(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn path_dirs(&self) -> Vec<PathBuf> {
            vec![self.0.clone()]
        }
        fn is_program(&self, path: &Path) -> bool {
            ThisMachine.is_program(path)
        }
        fn subfolders(&self, _: &Path) -> Vec<PathBuf> {
            Vec::new()
        }
    }

    fn script(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn get<'a>(all: &'a [Converter], name: &str) -> &'a Converter {
        all.iter().find(|c| c.name == name).unwrap()
    }

    /// One test, not several: a script that is still open for writing in a process another test just forked
    /// cannot be started ("text file busy").
    #[test]
    fn each_kind_of_answer() {
        let t = tempfile::tempdir().unwrap();
        // Reads the file it is given, and must be started in a folder of its own.
        script(
            t.path(),
            "ffmpeg",
            r#"[ "$1" = -version ] && { echo "ffmpeg version 7.1.1 Copyright"; exit 0; }
[ "$(head -c 4 "$5")" = "DSD " ] && [ -f probe.dsf ]"#,
        );
        script(
            t.path(),
            "sox",
            r#"[ "$1" = --version ] && { echo "sox:      SoX v14.4.2"; exit 0; }; exit 2"#,
        );
        script(t.path(), "sox_ng", "exec sleep 20");
        std::fs::write(t.path().join("dsd2pcm"), "not executable").unwrap();

        let limits = Limits {
            version: Duration::from_secs(2),
            probe: Duration::from_secs(2),
        };
        let t0 = Instant::now();
        let all = search(&Only(t.path().into()), limits).converters;
        assert!(t0.elapsed() < Duration::from_secs(15), "a hanging program is stopped");

        let c = get(&all, "FFmpeg");
        assert_eq!((c.version.as_str(), c.reads_dsf, c.problem.as_str()), ("7.1.1", ReadsDsf::Yes, ""));
        assert_eq!(c.path, t.path().join("ffmpeg").display().to_string());
        let c = get(&all, "SoX");
        assert_eq!((c.version.as_str(), c.reads_dsf), ("14.4.2", ReadsDsf::No));
        assert!(c.problem.contains("cannot read DSF"), "{}", c.problem);
        let c = get(&all, "SoX_ng");
        assert_eq!((c.installed, c.version.as_str(), c.reads_dsf), (true, "", ReadsDsf::Unknown));
        assert!(c.problem.contains("in time"), "{}", c.problem);
        assert!(!get(&all, "dsd2pcm").installed);
    }
}
