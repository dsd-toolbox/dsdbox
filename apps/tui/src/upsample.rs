//! What the Upsample page offers: the presets, the settings below them and the job they make. The lists and the words
//! are the desktop page's (`apps/tauri/ui/app.js`); a test compares the two.

use dsdbox_core::{ConvertSpec, DsdContainer, Existing, FileEstimate, JobSpec, LowPass, PcmFormat, UpsampleSpec};

/// The input types, as in the desktop file dialog.
pub const INPUTS: [&str; 10] = ["dsf", "dff", "wav", "flac", "aif", "aiff", "m4a", "mp3", "aac", "ogg"];

/// What a preset writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// DSD at this multiple of 44.1 kHz.
    Dsd(u32),
    /// 24-bit PCM at this rate in Hz.
    Pcm(u32),
}

pub const PRESETS: [(&str, Target); 8] = [
    ("DSD64 (PCM input only)", Target::Dsd(64)),
    ("DSD128", Target::Dsd(128)),
    ("DSD256", Target::Dsd(256)),
    ("DSD512", Target::Dsd(512)),
    ("DSD1024", Target::Dsd(1024)),
    ("PCM 88.2 kHz", Target::Pcm(88_200)),
    ("PCM 176.4 kHz", Target::Pcm(176_400)),
    ("PCM 352.8 kHz", Target::Pcm(352_800)),
];
pub const DEFAULT_PRESET: usize = 1;

pub fn target(preset: usize) -> Target {
    PRESETS[preset.min(PRESETS.len() - 1)].1
}

type List<T> = &'static [(T, &'static str)];

const CONTAINERS: List<DsdContainer> = &[(DsdContainer::Dsf, "DSF (keeps tags)"), (DsdContainer::Dff, "DFF (no tags)")];
const ORDERS: List<u32> = &[
    (5, "Order 5: widest safety margin"),
    (6, "Order 6: recommended"),
    (7, "Order 7: lower noise, less margin"),
    (8, "Order 8: lowest noise, least margin"),
];
const DEFAULT_ORDER: usize = 1;
const DSD_LOW_PASS: List<LowPass> = &[
    (LowPass::Auto, "Recommended: flat to 30 kHz, gentle"),
    (LowPass::Low, "Flat to 30 kHz, steep"),
    (LowPass::Standard, "Flat to 40 kHz"),
    (LowPass::Wide, "Flat to 80 kHz, keeps more DSD noise"),
];
const DSD_GAINS: List<i32> = &[
    (-6, "-6 dB: recommended, headroom for peaks"),
    (-3, "-3 dB: louder"),
    (0, "0 dB: loudest, peaks may be limited"),
];
const FORMATS: List<PcmFormat> = &[(PcmFormat::Flac, "FLAC (keeps DSF tags)"), (PcmFormat::Wav, "WAV (no tags)")];
const PCM_LOW_PASS: List<LowPass> = &[
    (LowPass::Auto, "Recommended: flat to 40 kHz"),
    (LowPass::Low, "Flat to 30 kHz"),
    (LowPass::Wide, "Flat to 80 kHz, keeps more DSD noise"),
];
const PCM_GAINS: List<i32> = &[
    (0, "0 dB: recommended, same level"),
    (3, "+3 dB: louder"),
    (6, "+6 dB: loudest, peaks may be clipped"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Format,
    Order,
    LowPass,
    Gain,
}

pub const KEYS: [Key; 4] = [Key::Format, Key::Order, Key::LowPass, Key::Gain];

impl Key {
    pub fn label(self, to: Target) -> &'static str {
        match (self, to) {
            (Key::Format, _) => "Format",
            (Key::Order, _) => "Noise shaping",
            (Key::LowPass, Target::Dsd(_)) => "Cutoff (DSD64 input)",
            (Key::LowPass, Target::Pcm(_)) => "Cutoff",
            (Key::Gain, _) => "Gain",
        }
    }
    /// The key that takes the next choice; its capital takes the one before.
    pub fn letter(self) -> char {
        match self {
            Key::Format => 'f',
            Key::Order => 'n',
            Key::LowPass => 'u',
            Key::Gain => 'g',
        }
    }
    fn default_choice(self) -> usize {
        if self == Key::Order {
            DEFAULT_ORDER
        } else {
            0
        }
    }
}

fn words<T>(l: List<T>) -> Vec<&'static str> {
    l.iter().map(|c| c.1).collect()
}

/// The words of a setting's choices; empty when this kind of output does not have the setting.
fn choices(to: Target, key: Key) -> Vec<&'static str> {
    match (to, key) {
        (Target::Dsd(_), Key::Format) => words(CONTAINERS),
        (Target::Dsd(_), Key::Order) => words(ORDERS),
        (Target::Dsd(_), Key::LowPass) => words(DSD_LOW_PASS),
        (Target::Dsd(_), Key::Gain) => words(DSD_GAINS),
        (Target::Pcm(_), Key::Format) => words(FORMATS),
        (Target::Pcm(_), Key::Order) => vec![],
        (Target::Pcm(_), Key::LowPass) => words(PCM_LOW_PASS),
        (Target::Pcm(_), Key::Gain) => words(PCM_GAINS),
    }
}

/// Whether the engine takes this choice at the preset's rate.
fn offered(to: Target, key: Key, i: usize) -> bool {
    match (to, key) {
        (Target::Dsd(128), Key::Order) => ORDERS[i].0 != 8,
        (Target::Pcm(88_200), Key::LowPass) => PCM_LOW_PASS[i].0 != LowPass::Wide,
        _ => true,
    }
}

/// The chosen settings: for each kind of output, one place in the list of each `Key`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    dsd: [usize; 4],
    pcm: [usize; 4],
}

impl Default for Settings {
    fn default() -> Self {
        let d = KEYS.map(Key::default_choice);
        Settings { dsd: d, pcm: d }
    }
}

impl Settings {
    fn of(&self, to: Target) -> &[usize; 4] {
        match to {
            Target::Dsd(_) => &self.dsd,
            Target::Pcm(_) => &self.pcm,
        }
    }
    fn of_mut(&mut self, to: Target) -> &mut [usize; 4] {
        match to {
            Target::Dsd(_) => &mut self.dsd,
            Target::Pcm(_) => &mut self.pcm,
        }
    }
    /// The chosen words; `None` when this kind of output does not have the setting.
    pub fn chosen(&self, to: Target, key: Key) -> Option<&'static str> {
        choices(to, key).get(self.of(to)[key as usize]).copied()
    }
    /// Takes the next choice (`d` = 1) or the one before (`d` = -1) that is offered.
    pub fn cycle(&mut self, to: Target, key: Key, d: i32) {
        let n = choices(to, key).len();
        if n == 0 {
            return;
        }
        let v = &mut self.of_mut(to)[key as usize];
        loop {
            *v = (*v as i32 + d).rem_euclid(n as i32) as usize;
            if offered(to, key, *v) {
                return;
            }
        }
    }
    /// After a change of preset: a choice that is not offered any more goes back to the recommended one.
    pub fn fit(&mut self, to: Target) {
        for key in KEYS {
            if !choices(to, key).is_empty() && !offered(to, key, self.of(to)[key as usize]) {
                self.of_mut(to)[key as usize] = key.default_choice();
            }
        }
    }
    /// The core's job for one file.
    pub fn spec(&self, to: Target, input: String, out_dir: String) -> JobSpec {
        let [format, order, low_pass, gain] = *self.of(to);
        match to {
            Target::Dsd(mult) => JobSpec::Upsample(UpsampleSpec {
                input: input.into(),
                out_dir: out_dir.into(),
                mult,
                container: CONTAINERS[format].0,
                existing: Existing::default(),
                low_pass: DSD_LOW_PASS[low_pass].0,
                gain_db: DSD_GAINS[gain].0,
                order: ORDERS[order].0,
            }),
            Target::Pcm(rate_hz) => JobSpec::Convert(ConvertSpec {
                input: input.into(),
                out_dir: out_dir.into(),
                rate_hz,
                format: FORMATS[format].0,
                bits: 24,
                existing: Existing::default(),
                low_pass: PCM_LOW_PASS[low_pass].0,
                gain_db: PCM_GAINS[gain].0,
            }),
        }
    }
}

/// The largest size the core can estimate for a WAV file that still fits the format: its sizes are 32-bit numbers,
/// and the estimate adds up to 64 KiB for headers.
const WAV_MAX: u64 = u32::MAX as u64 - 100 + 64 * 1024;

/// Whether the job needs a WAV file above the 4 GB the format allows, and so will fail. PCM output goes through a
/// 24-bit WAV, FLAC too; an input that is decoded first (AIFF, M4A, MP3, AAC, Ogg) goes through a temporary one.
pub fn too_long(to: Target, e: &FileEstimate) -> bool {
    let wav = match to {
        Target::Dsd(_) => e.temp_bytes,
        Target::Pcm(_) => e.bytes.max(e.temp_bytes),
    };
    wav > WAV_MAX
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: &str = include_str!("../../tauri/ui/app.js");

    fn between<'a>(s: &'a str, from: &str, to: &str) -> &'a str {
        let s = &s[s.find(from).unwrap_or_else(|| panic!("no {from} in app.js")) + from.len()..];
        &s[..s.find(to).unwrap()]
    }

    #[test]
    fn the_lists_are_the_desktop_pages() {
        let js = between(DESKTOP, "const UPSAMPLE_CHOICES = {", "\n};");
        let (dsd, pcm) = js.split_once("\n  pcm: {").expect("a pcm part");
        for (part, to) in [(dsd, Target::Dsd(256)), (pcm, Target::Pcm(176_400))] {
            let mut n = 0;
            for key in KEYS {
                for w in choices(to, key) {
                    assert!(part.contains(&format!("'{w}'")), "{to:?} {key:?}: {w}");
                    n += 1;
                }
                if !choices(to, key).is_empty() {
                    let l = key.label(to);
                    assert!(part.contains(&format!("['{l}'")), "{to:?}: {l}");
                }
            }
            // each choice of the desktop list ends with its test: `all` or `v => ...`
            assert_eq!(part.matches("', all]").count() + part.matches("', v =>").count(), n, "{to:?}");
        }
        let presets = between(DESKTOP, "const UPSAMPLE_PRESETS = [", "\n];");
        for (name, to) in PRESETS {
            let v = match to {
                Target::Dsd(n) | Target::Pcm(n) => n,
            };
            assert!(presets.contains(&format!("['{name}', {v}]")), "{name}");
        }
        assert_eq!(presets.matches("['").count(), PRESETS.len());
        let exts = INPUTS.map(|e| format!("'{e}'")).join(", ");
        assert!(DESKTOP.contains(&format!("Upsample: [{exts}]")), "{exts}");
    }

    #[test]
    fn a_choice_the_rate_does_not_allow_is_skipped_and_reset() {
        let (d128, d256) = (Target::Dsd(128), Target::Dsd(256));
        let mut s = Settings::default();
        s.cycle(d128, Key::Order, 1);
        s.cycle(d128, Key::Order, 1);
        assert_eq!(s.chosen(d128, Key::Order), Some(ORDERS[0].1), "order 8 is not for DSD128");
        s.cycle(d256, Key::Order, -1);
        assert_eq!(s.chosen(d256, Key::Order), Some(ORDERS[3].1));
        s.fit(d256);
        assert_eq!(s.chosen(d256, Key::Order), Some(ORDERS[3].1));
        s.fit(d128);
        assert_eq!(s.chosen(d128, Key::Order), Some(ORDERS[DEFAULT_ORDER].1));
        // PCM has no noise shaping, and its settings are its own
        let pcm = Target::Pcm(88_200);
        s.cycle(pcm, Key::Order, 1);
        assert_eq!(s.chosen(pcm, Key::Order), None);
        s.cycle(pcm, Key::LowPass, -1);
        assert_eq!(s.chosen(pcm, Key::LowPass), Some(PCM_LOW_PASS[1].1), "no wide filter at 88.2 kHz");
        assert_eq!(s.chosen(d128, Key::LowPass), Some(DSD_LOW_PASS[0].1));
    }

    #[test]
    fn the_defaults_are_the_cores() {
        let s = Settings::default();
        let JobSpec::Upsample(u) = s.spec(target(DEFAULT_PRESET), "a.dsf".into(), "o".into()) else {
            panic!("not an upsampling")
        };
        assert_eq!(
            (u.mult, u.gain_db, u.order, u.low_pass),
            (128, dsdbox_core::UPSAMPLE_GAIN_DB, dsdbox_core::UPSAMPLE_ORDER, LowPass::Auto)
        );
        let JobSpec::Convert(c) = s.spec(Target::Pcm(88_200), "a.dsf".into(), "o".into()) else {
            panic!("not a conversion")
        };
        assert_eq!((c.rate_hz, c.format, c.bits, c.gain_db), (88_200, PcmFormat::Flac, 24, 0));
    }

    #[test]
    fn a_wav_above_4_gb_is_too_long() {
        let e = |bytes, temp_bytes| FileEstimate {
            known: true,
            bytes,
            temp_bytes,
            ..Default::default()
        };
        const GB5: u64 = 5_000_000_000;
        let (dsd, pcm) = (Target::Dsd(256), Target::Pcm(352_800));
        assert!(too_long(pcm, &e(GB5, 0)));
        assert!(!too_long(pcm, &e(4_000_000_000, 4_000_000_000)));
        // a DSD file may be as long as it likes; the WAV a decoded input goes through may not
        assert!(!too_long(dsd, &e(GB5, 0)));
        assert!(too_long(dsd, &e(1, GB5)));
    }
}
