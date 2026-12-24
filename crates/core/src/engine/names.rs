//! Which input owns which output file. Two inputs with one file name (the stereo and the multichannel folder of a
//! disc) map to one output name: the second gets `name (2)`, so neither is skipped as "already there" or replaces
//! the other. The numbers follow the order of the jobs, so the same run again finds its own files.

use crate::model::{Existing, JobSpec};
use std::collections::HashMap;
use std::path::{absolute, Path, PathBuf};

/// The output files given out so far, each with its input.
#[derive(Clone, Default)]
pub(crate) struct Names(HashMap<PathBuf, PathBuf>);

/// The same file, however its path was written. Windows and macOS do not tell upper and lower case apart.
fn key(p: &Path) -> PathBuf {
    let p = absolute(p).unwrap_or_else(|_| p.to_path_buf());
    if cfg!(any(windows, target_os = "macos")) {
        p.to_string_lossy().to_lowercase().into()
    } else {
        p
    }
}

impl Names {
    /// The output file of a conversion or an upsampling; `None` for the other kinds of job. The same input gets the
    /// same file again. With `KeepBoth` the engine itself finds a free name when the job runs.
    pub fn take(&mut self, spec: &JobSpec) -> Option<PathBuf> {
        let (input, path, existing) = match spec {
            JobSpec::Convert(s) => (&s.input, super::convert::output_path(s), s.existing),
            JobSpec::Upsample(s) => (&s.input, super::upsample::output_path(s), s.existing),
            _ => return None,
        };
        if existing == Existing::KeepBoth {
            return Some(path);
        }
        let input = absolute(input).unwrap_or_else(|_| input.clone());
        let free = |p: &Path| self.0.get(&key(p)).is_none_or(|owner| *owner == input);
        let path = if free(&path) { path } else { super::numbered(&path, free) };
        self.0.insert(key(&path), input);
        Some(path)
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
}
