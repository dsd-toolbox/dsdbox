//! Which input owns which output file. Two inputs with one file name (the stereo and the multichannel folder of a
//! disc) map to one output name: the second gets `name (2)`, so neither is skipped as "already there" or replaces
//! the other. The numbers follow the order of the jobs, so the same run again finds its own files. After a
//! restart the kept runs say whose the files are.

use crate::model::{Existing, JobSpec};
use std::collections::HashMap;
use std::path::{absolute, Path, PathBuf};

#[derive(Clone)]
struct Owner {
    input: PathBuf,
    /// Known from a kept run, not from a job of this session: it counts only while the file is there.
    kept: bool,
}

/// The output files given out so far, each with its input.
#[derive(Clone, Default)]
pub(crate) struct Names {
    owners: HashMap<PathBuf, Owner>,
    /// The file an input got, by the name it asked for.
    given: HashMap<(PathBuf, PathBuf), PathBuf>,
}

/// The same file, however its path was written. Windows and macOS do not tell upper and lower case apart.
fn key(p: &Path) -> PathBuf {
    let p = absolute(p).unwrap_or_else(|_| p.to_path_buf());
    if cfg!(any(windows, target_os = "macos")) {
        p.to_string_lossy().to_lowercase().into()
    } else {
        p
    }
}

/// The input of a conversion or an upsampling and the output file it asks for; `None` for the other kinds of job.
fn asked(spec: &JobSpec) -> Option<(&Path, PathBuf, Existing)> {
    match spec {
        JobSpec::Convert(s) => Some((&s.input, super::convert::output_path(s), s.existing)),
        JobSpec::Upsample(s) => Some((&s.input, super::upsample::output_path(s), s.existing)),
        _ => None,
    }
}

impl Names {
    /// Learns from a kept run which file its input owns; call it for the oldest run first. Runs with `KeepBoth` are
    /// left out, and so are relative paths: this session may have another working folder.
    pub fn learn(&mut self, spec: &JobSpec, output: &Path) {
        let Some((input, path, existing)) = asked(spec) else { return };
        if existing == Existing::KeepBoth || !input.is_absolute() || !output.is_absolute() {
            return;
        }
        if self.owners.get(&key(output)).is_none_or(|o| o.kept) {
            self.give(input.into(), &path, output.into(), true);
        }
    }

    /// The output file of a conversion or an upsampling; `None` for the other kinds of job. The same input gets the
    /// same file again. With `KeepBoth` the engine itself finds a free name when the job runs.
    pub fn take(&mut self, spec: &JobSpec) -> Option<PathBuf> {
        let (input, path, existing) = asked(spec)?;
        if existing == Existing::KeepBoth {
            return Some(path);
        }
        let input = absolute(input).unwrap_or_else(|_| input.into());
        let own = self.given.get(&(key(&path), input.clone()));
        let free = |p: &Path| self.owner(p).is_none_or(|owner| owner == input);
        let output = match own.filter(|p| self.owner(p) == Some(input.as_path())) {
            Some(own) => own.clone(),
            None if free(&path) => path.clone(),
            None => super::numbered(&path, free),
        };
        self.give(input, &path, output.clone(), false);
        Some(output)
    }

    fn owner(&self, p: &Path) -> Option<&Path> {
        let o = self.owners.get(&key(p))?;
        (!o.kept || p.exists()).then_some(o.input.as_path())
    }

    fn give(&mut self, input: PathBuf, asked: &Path, output: PathBuf, kept: bool) {
        self.owners.insert(
            key(&output),
            Owner {
                input: input.clone(),
                kept,
            },
        );
        self.given.insert((key(asked), input), output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ConvertSpec, PcmFormat};

    fn spec(input: &str, existing: Existing) -> JobSpec {
        JobSpec::Convert(ConvertSpec {
            input: input.into(),
            out_dir: "out".into(),
            rate_hz: 88_200,
            format: PcmFormat::Wav,
            bits: 24,
            existing,
            low_pass: Default::default(),
            gain_db: 0,
        })
    }

    #[test]
    fn every_input_has_a_name_of_its_own_and_keeps_it() {
        for existing in [Existing::Skip, Existing::Replace] {
            let mut n = Names::default();
            let mut take = |input| n.take(&spec(input, existing)).unwrap();
            assert_eq!(take("a/1.dsf"), Path::new("out/1-88200.wav"));
            assert_eq!(take("b/1.dsf"), Path::new("out/1-88200 (2).wav"));
            assert_eq!(take("c/1.dsf"), Path::new("out/1-88200 (3).wav"));
            assert_eq!(take("a/2.dsf"), Path::new("out/2-88200.wav"));
            // a retry, or the same file added again
            assert_eq!(take("b/1.dsf"), Path::new("out/1-88200 (2).wav"));
            assert_eq!(take("./a/1.dsf"), Path::new("out/1-88200.wav"));
        }
    }

    #[test]
    fn keep_both_leaves_the_name_to_the_engine() {
        let mut n = Names::default();
        for input in ["a/1.dsf", "b/1.dsf"] {
            assert_eq!(n.take(&spec(input, Existing::KeepBoth)).unwrap(), Path::new("out/1-88200.wav"));
        }
    }

    #[test]
    fn kept_runs_say_whose_a_file_is_while_it_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let spec = |album: &str, existing| {
            let JobSpec::Convert(mut s) = spec("x", existing) else {
                unreachable!()
            };
            s.input = dir.path().join(album).join("1.dsf");
            s.out_dir = dir.path().into();
            JobSpec::Convert(s)
        };
        let [plain, second, third] = ["1-88200.wav", "1-88200 (2).wav", "1-88200 (3).wav"].map(|n| dir.path().join(n));
        let write = |p: &Path| std::fs::write(p, "x").unwrap();
        write(&plain);
        write(&second);
        let learnt = |runs: &[(&str, Existing, &PathBuf)]| {
            let mut n = Names::default();
            for (album, existing, output) in runs {
                n.learn(&spec(album, *existing), output);
            }
            n
        };
        let (skip, replace) = (Existing::Skip, Existing::Replace);
        let both = learnt(&[("a", skip, &plain), ("b", skip, &second)]);
        assert_eq!(both.clone().take(&spec("b", replace)).unwrap(), second);
        assert_eq!(both.clone().take(&spec("a", replace)).unwrap(), plain);
        assert_eq!(both.clone().take(&spec("c", replace)).unwrap(), third);
        // the user removed the first run from the list
        let mut n = learnt(&[("b", skip, &second)]);
        assert_eq!(n.take(&spec("b", replace)).unwrap(), second);
        // the newest run that wrote a file owns it
        let mut n = learnt(&[("a", skip, &plain), ("b", replace, &plain)]);
        assert_eq!(n.take(&spec("a", replace)).unwrap(), second);
        assert_eq!(n.take(&spec("b", replace)).unwrap(), plain);
        // KeepBoth is left out
        let mut n = learnt(&[("a", Existing::KeepBoth, &plain)]);
        assert_eq!(n.take(&spec("b", replace)).unwrap(), plain);
        // files that have gone leave their names free
        std::fs::remove_file(&plain).unwrap();
        std::fs::remove_file(&second).unwrap();
        assert_eq!(both.clone().take(&spec("c", skip)).unwrap(), plain);
    }
}
