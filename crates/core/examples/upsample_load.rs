//! Time and memory of one job on a long file, for the figures behind `engine::estimate::Speed`. Linux only.
//!
//!     cargo run --release -p dsd-toolbox-core --example upsample_load -- gen in.dsf CHANNELS MINUTES
//!     cargo run --release -p dsd-toolbox-core --example upsample_load -- MULT|pcm|check in.dsf OUT_DIR
use dsd_toolbox_core::*;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let input = std::path::PathBuf::from(&a[1]);
    if a[0] == "gen" {
        let s = dsd_upsample::testsignal::Sine {
            freq: 1000,
            level_db: -6.0,
            seconds: a[3].parse::<f64>().unwrap() * 60.0,
            channels: a[2].parse().unwrap(),
        };
        return dsd_upsample::testsignal::write_dsd(&input, 64, &s).unwrap();
    }
    let out_dir = std::path::PathBuf::from(&a[2]);
    let spec = match a[0].as_str() {
        "check" => serde_json::json!({ "kind": "analyse", "input": input, "out_dir": out_dir }),
        "pcm" => serde_json::json!({ "kind": "convert", "input": input, "out_dir": out_dir, "rate_hz": 176_400 }),
        m => serde_json::json!({ "kind": "upsample", "input": input, "out_dir": out_dir, "mult": m.parse::<u32>().unwrap() }),
    };
    let spec: JobSpec = serde_json::from_value(spec).unwrap();
    let units = engine::estimate::units(&spec);
    let (core, _rx) = Core::new();
    let e = core.estimate(std::slice::from_ref(&spec));
    let t = Instant::now();
    let id = core.submit(spec);
    core.wait(id, Duration::from_secs(3600)).expect("finished within an hour");
    let secs = t.elapsed().as_secs_f64();
    let r = core.results().pop().unwrap();
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status.lines().find(|l| l.starts_with("VmHWM")).unwrap_or("VmHWM unknown");
    println!(
        "{} {:?}: {secs:.1} s (estimated {:.1} s, {:?} s per unit), {peak}, estimated {} bytes, {}",
        a[0],
        r.outcome,
        e.seconds,
        units.map(|u| secs / u),
        e.bytes,
        r.detail
    );
    assert_eq!(r.outcome, Outcome::Done);
}
