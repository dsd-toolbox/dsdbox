use dsdbox_core::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn testdata(n: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(n)
}
const T: Duration = Duration::from_secs(300);

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

#[test]
fn shutdown_stops_every_job_and_leaves_no_partial_file() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    for mult in [1024, 512, 256] {
        core.submit(JobSpec::Upsample(UpsampleSpec {
            existing: Default::default(),
            input: testdata("test-stereo-dsd64-1khz.dsf"),
            out_dir: dir.path().into(),
            mult,
            container: DsdContainer::Dsf,
            low_pass: Default::default(),
            gain_db: UPSAMPLE_GAIN_DB,
            order: UPSAMPLE_ORDER,
        }));
    }
    assert!(core.shutdown(T));
    let jobs = core.jobs();
    assert_eq!(jobs.len(), 3);
    assert!(jobs.iter().all(|j| j.state.is_finished()));
    // the queued ones never ran, whatever the first one managed to do
    assert!(jobs[1..].iter().all(|j| j.state == JobState::Cancelled));
    let done = jobs.iter().filter(|j| j.state == JobState::Done).count();
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, done);
}

#[test]
fn convert_makes_a_valid_wav() {
    let dir = tempfile::tempdir().unwrap();
    let (core, rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-1khz.dsf"),
        out_dir: dir.path().into(),
        rate_hz: 88_200,
        format: PcmFormat::Wav,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    let res = core.results();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].outcome, Outcome::Done);
    let out = PathBuf::from(&res[0].output);
    let b = std::fs::read(&out).unwrap();
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(&b[8..12], b"WAVE");
    // find fmt and data
    let mut o = 12;
    let (mut ch, mut rate, mut bits, mut data) = (0, 0, 0, 0);
    while o + 8 <= b.len() {
        let sz = u32le(&b, o + 4) as usize;
        match &b[o..o + 4] {
            b"fmt " => {
                ch = u16le(&b, o + 10);
                rate = u32le(&b, o + 12);
                bits = u16le(&b, o + 22);
            }
            b"data" => {
                data = sz;
                break;
            }
            _ => {}
        }
        o += 8 + sz + (sz & 1);
    }
    assert_eq!((ch, rate, bits), (2, 88_200, 24));
    // input DSD64 stereo file: 1417308 bytes -> ~ (bytes/ch*8)/32 samples per channel
    let frames = data / (2 * 3);
    assert!(frames > 40_000 && frames < 200_000, "frames {frames}");
    // events were sent, ending with a result
    let evs: Vec<Event> = rx.try_iter().collect();
    assert!(evs.iter().any(|e| matches!(e, Event::Job(j) if j.state == JobState::Running)));
    assert!(evs.iter().any(|e| matches!(e, Event::Result(_))));
}

#[test]
fn upsample_makes_a_valid_dsf() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Upsample(UpsampleSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.path().into(),
        mult: 128,
        container: DsdContainer::Dsf,
        low_pass: Default::default(),
        gain_db: UPSAMPLE_GAIN_DB,
        order: UPSAMPLE_ORDER,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    let out = PathBuf::from(&core.results()[0].output);
    let b = std::fs::read(&out).unwrap();
    assert_eq!(&b[..4], b"DSD ");
    // fmt chunk at 28: sampling frequency at +24 of chunk start (28+24)
    assert_eq!(&b[28..32], b"fmt ");
    assert_eq!(u32le(&b, 28 + 28), 5_644_800);
    assert_eq!(u32le(&b, 28 + 24), 2);
    // output is about twice the input size
    let inp = std::fs::metadata(testdata("test-stereo-dsd64-440hz.dsf")).unwrap().len();
    let out_len = b.len() as u64;
    assert!(out_len > inp * 3 / 2 && out_len < inp * 5 / 2, "{inp} -> {out_len}");
}

#[test]
fn cancel_stops_a_job_and_leaves_no_output() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Upsample(UpsampleSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.path().into(),
        mult: 256,
        container: DsdContainer::Dsf,
        low_pass: Default::default(),
        gain_db: UPSAMPLE_GAIN_DB,
        order: UPSAMPLE_ORDER,
    }));
    let id2 = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-1khz.dsf"),
        out_dir: dir.path().into(),
        rate_hz: 88_200,
        format: PcmFormat::Wav,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    // second job is queued: cancel it directly, first while running
    core.cancel(id2);
    assert_eq!(core.job(id2).unwrap().state, JobState::Cancelled);
    std::thread::sleep(Duration::from_millis(300));
    core.cancel(id);
    let j = core.wait(id, T).unwrap();
    assert!(matches!(j.state, JobState::Cancelled | JobState::Done), "{:?}", j.state);
    if j.state == JobState::Cancelled {
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "partial output left behind");
    }
}

#[test]
fn bad_input_fails_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("x.dsf");
    std::fs::write(&bad, b"not a dsf").unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: bad,
        out_dir: dir.path().join("o"),
        rate_hz: 88_200,
        format: PcmFormat::Wav,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(matches!(&core.results()[0].outcome, Outcome::Failed(m) if !m.is_empty()));
    let r = core.retry(id);
    assert!(r.is_some());
}

#[test]
fn iso_probe_and_extract() {
    let iso = testdata("full-text.iso");
    let (core, _rx) = Core::new();
    let info = core.probe_iso(&iso).unwrap();
    assert_eq!(info.title, "Album title");
    assert_eq!(info.areas[0].tracks.len(), 3);
    let dir = tempfile::tempdir().unwrap();
    let id = core.submit(JobSpec::DiscIso(IsoSpec {
        existing: Default::default(),
        iso: iso.clone(),
        out_dir: dir.path().into(),
        area: None,
        tracks: vec![],
        lookup: false,
        container: DsdContainer::Dsf,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    let r = &core.results()[0];
    assert_eq!(r.outputs.len(), 3);
    for o in &r.outputs {
        let b = std::fs::read(o).unwrap();
        assert_eq!(&b[..4], b"DSD ", "{o}");
        // DSF header: total file size field at offset 12
        assert_eq!(u64::from_le_bytes(b[12..20].try_into().unwrap()), b.len() as u64);
    }
    // DFF too
    let id = core.submit(JobSpec::DiscIso(IsoSpec {
        existing: Default::default(),
        iso,
        out_dir: dir.path().join("dff"),
        area: None,
        tracks: vec![2],
        container: DsdContainer::Dff,
        lookup: false,
    }));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    let o = core.results().last().unwrap().outputs[0].clone();
    assert_eq!(&std::fs::read(o).unwrap()[..4], b"FRM8");
}

#[test]
fn measure_says_later_beta() {
    let (core, _rx) = Core::new();
    assert!(!core.measure_status().tool.installed);
    assert!(core.measure_status().tool.problem.contains("later beta"));
    let id = core.submit(JobSpec::Measure(MeasureSpec {
        converter: "reference".into(),
        profile: MeasureProfile::Quick,
        out_dir: std::env::temp_dir(),
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(j.message.contains("later beta"));
}

fn simulator(rate: f64) -> dsdbox_sacd::ps3::sim::Simulator {
    simulator_of(testdata("full-text.iso"), rate)
}

fn simulator_of(iso: PathBuf, rate: f64) -> dsdbox_sacd::ps3::sim::Simulator {
    use dsdbox_sacd::ps3::sim::{SimOptions, Simulator};
    use dsdbox_sacd::source::{open_disc, Ctx, IsoSource};
    use dsdbox_sacd::{CancelToken, DiscSource, Want};
    let opened = IsoSource(iso.clone())
        .open(
            Want::Toc,
            &mut Ctx {
                cancel: &CancelToken::new(),
                events: &mut |_| {},
                workdir: &std::env::temp_dir(),
            },
        )
        .unwrap();
    let disc = open_disc(&opened.image).unwrap();
    let mut o = SimOptions::new(iso);
    o.bind = "127.0.0.1:0".parse().unwrap();
    o.areas = disc
        .toc()
        .areas
        .iter()
        .map(|a| (i64::from(a.audio_start_lsn), i64::from(a.audio_end_lsn)))
        .collect();
    o.rate = rate;
    Simulator::start(o).unwrap()
}

#[test]
fn ps3_probe_and_copy_through_the_simulator() {
    let mut sim = simulator(0.0);
    let (host, port) = (sim.address.ip().to_string(), sim.address.port());
    let (core, _rx) = Core::new();
    assert!(core.ps3_status(&host, port).reachable);
    let info = core.probe_ps3(&host, port).unwrap();
    assert_eq!(info.title, "Album title");
    assert_eq!(info.areas[0].tracks.len(), 3);
    let dir = tempfile::tempdir().unwrap();
    let id = core.submit(JobSpec::DiscPs3(Ps3Spec {
        existing: Default::default(),
        host,
        port,
        out_dir: dir.path().into(),
        container: DsdContainer::Dsf,
        area: None,
        tracks: vec![],
        lookup: false,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    let r = &core.results()[0];
    assert_eq!(r.outputs.len(), 3);
    for o in &r.outputs {
        assert_eq!(&std::fs::read(o).unwrap()[..4], b"DSD ");
    }
    // no temporary copy of the disc is left behind
    let left: Vec<_> = walk(dir.path())
        .into_iter()
        .filter(|p| !r.outputs.contains(&p.display().to_string()))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    sim.stop();
}

/// The test disc with a multichannel area added: a second area TOC after the end of the image, listed in
/// the three copies of the master TOC. It points at the stereo area's audio, marked as DSD with two
/// channels, so both areas can be read.
fn two_area_iso(dir: &Path) -> PathBuf {
    const S: usize = 2048;
    let mut b = std::fs::read(testdata("full-text.iso")).unwrap();
    let u32be = |b: &[u8], o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let master = 510 * S;
    assert_eq!(&b[master..master + 8], b"SACDMTOC");
    let (toc, size) = (u32be(&b, master + 64), u16::from_be_bytes([b[master + 84], b[master + 85]]));
    let mut area = b[toc * S..(toc + size as usize) * S].to_vec();
    assert_eq!(&area[..8], b"TWOCHTOC");
    area[..8].copy_from_slice(b"MULCHTOC");
    let first = (b.len() / S) as u32;
    for m in [510, 520, 530] {
        let o = m * S;
        b[o + 72..o + 76].copy_from_slice(&first.to_be_bytes());
        b[o + 76..o + 80].copy_from_slice(&(first + u32::from(size)).to_be_bytes());
        b[o + 86..o + 88].copy_from_slice(&size.to_be_bytes());
    }
    b.extend_from_slice(&area);
    b.extend_from_slice(&area);
    let p = dir.join("two-areas.iso");
    std::fs::write(&p, b).unwrap();
    p
}

#[test]
fn both_areas_are_copied_from_an_iso_and_from_a_ps3() {
    let src = tempfile::tempdir().unwrap();
    let iso = two_area_iso(src.path());
    let (core, _rx) = Core::new();
    let info = core.probe_iso(&iso).unwrap();
    let areas: Vec<_> = info.areas.iter().map(|a| (a.area, a.tracks.len())).collect();
    assert_eq!(areas, [(AreaChoice::Stereo, 3), (AreaChoice::Multichannel, 3)]);

    let mut sim = simulator_of(iso.clone(), 0.0);
    let (host, port) = (sim.address.ip().to_string(), sim.address.port());
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let from_iso = JobSpec::DiscIso(IsoSpec {
        existing: Default::default(),
        iso,
        out_dir: a.path().into(),
        area: Some(AreaChoice::Both),
        tracks: vec![],
        lookup: false,
        container: DsdContainer::Dsf,
    });
    let from_ps3 = JobSpec::DiscPs3(Ps3Spec {
        existing: Default::default(),
        host,
        port,
        out_dir: b.path().into(),
        container: DsdContainer::Dsf,
        area: Some(AreaChoice::Both),
        tracks: vec![],
        lookup: false,
    });
    let mut trees = Vec::new();
    for (spec, dir) in [(from_iso, a.path()), (from_ps3, b.path())] {
        assert_eq!(core.check_existing(std::slice::from_ref(&spec)).unwrap().total, 6);
        let id = core.submit(spec);
        let j = core.wait(id, T).unwrap();
        assert_eq!(j.state, JobState::Done, "{}", j.message);
        let r = core.results().pop().unwrap();
        assert_eq!(r.outputs.len(), 6);
        // each area has its own album folder, and "Open folder" shows the one that holds both
        let mut albums: Vec<_> = r.outputs.iter().map(|o| Path::new(o).parent().unwrap().to_path_buf()).collect();
        albums.dedup();
        assert_eq!(albums.len(), 2, "{albums:?}");
        assert!(albums.iter().all(|d| d.parent() == Some(Path::new(&r.out_dir))), "{}", r.out_dir);
        let mut files: Vec<_> = walk(dir)
            .into_iter()
            .map(|p| (p.strip_prefix(dir).unwrap().to_path_buf(), std::fs::read(&p).unwrap()))
            .collect();
        files.sort();
        assert_eq!(files.len(), 6);
        trees.push(files);
    }
    assert!(trees[0] == trees[1], "the PS3 copy differs from the ISO copy");
    sim.stop();
}

#[test]
fn both_areas_of_a_stereo_disc_is_the_stereo_area() {
    let (core, _rx) = Core::new();
    let dir = tempfile::tempdir().unwrap();
    let id = core.submit(JobSpec::DiscIso(IsoSpec {
        existing: Default::default(),
        iso: testdata("full-text.iso"),
        out_dir: dir.path().into(),
        area: Some(AreaChoice::Both),
        tracks: vec![],
        lookup: false,
        container: DsdContainer::Dsf,
    }));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    assert_eq!(core.results()[0].outputs.len(), 3);
}

#[test]
fn a_ps3_address_that_is_not_a_plain_host_is_refused_everywhere() {
    let (core, _rx) = Core::new();
    let dir = tempfile::tempdir().unwrap();
    for host in ["http://127.0.0.1", "127.0.0.1:2002", "127.0.0.1/disc", "/dev/sr0", ""] {
        let st = core.ps3_status(host, 2002);
        assert!(!st.reachable && st.message.contains("PS3 address"), "{host}: {}", st.message);
        assert!(core.probe_ps3(host, 2002).unwrap_err().contains("PS3 address"), "{host}");
        let spec = JobSpec::DiscPs3(Ps3Spec {
            existing: Default::default(),
            host: host.into(),
            port: 2002,
            out_dir: dir.path().join("out"),
            container: DsdContainer::Dsf,
            area: None,
            tracks: vec![],
            lookup: false,
        });
        assert!(core.check_existing(std::slice::from_ref(&spec)).is_err(), "{host}");
        let id = core.submit(spec);
        let j = core.wait(id, T).unwrap();
        assert_eq!(j.state, JobState::Failed, "{host}");
        assert!(j.message.contains("PS3 address"), "{}", j.message);
    }
    assert!(!dir.path().join("out").exists());
}

#[test]
fn ps3_copy_can_be_cancelled() {
    let mut sim = simulator(20_000.0); // bytes per second: the copy takes a minute
    let (host, port) = (sim.address.ip().to_string(), sim.address.port());
    let (core, _rx) = Core::new();
    let dir = tempfile::tempdir().unwrap();
    let id = core.submit(JobSpec::DiscPs3(Ps3Spec {
        existing: Default::default(),
        host,
        port,
        out_dir: dir.path().into(),
        container: DsdContainer::Dsf,
        area: None,
        tracks: vec![],
        lookup: false,
    }));
    std::thread::sleep(Duration::from_millis(800));
    core.cancel(id);
    let j = core.wait(id, Duration::from_secs(20)).unwrap();
    assert_eq!(j.state, JobState::Cancelled);
    assert!(walk(dir.path()).is_empty(), "{:?}", walk(dir.path()));
    sim.stop();
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}

// ---- formats

fn run_convert(format: PcmFormat, bits: u32, rate: u32, dir: &Path) -> PathBuf {
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.into(),
        rate_hz: rate,
        format,
        bits,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    PathBuf::from(&core.results()[0].output)
}

/// Samples of a WAV (16 or 24 bit PCM), interleaved.
fn wav_samples(path: &Path) -> (u32, u32, Vec<i32>) {
    let b = std::fs::read(path).unwrap();
    let mut o = 12;
    let (mut ch, mut rate, mut bits) = (0u32, 0u32, 0u32);
    loop {
        let sz = u32le(&b, o + 4) as usize;
        match &b[o..o + 4] {
            b"fmt " => {
                ch = u32::from(u16le(&b, o + 10));
                rate = u32le(&b, o + 12);
                bits = u32::from(u16le(&b, o + 22));
            }
            b"data" => {
                let d = &b[o + 8..o + 8 + sz];
                let w = (bits / 8) as usize;
                let v = d
                    .chunks_exact(w)
                    .map(|c| {
                        let mut x = [0u8; 4];
                        x[4 - w..].copy_from_slice(c);
                        i32::from_le_bytes(x) >> (8 * (4 - w))
                    })
                    .collect();
                return (ch, rate, v);
            }
            _ => {}
        }
        o += 8 + sz + (sz & 1);
    }
}

fn flac_samples(path: &Path) -> (u32, u32, u32, Vec<i32>) {
    let mut r = claxon::FlacReader::open(path).unwrap();
    let i = r.streaminfo();
    let v: Vec<i32> = r.samples().map(|s| s.unwrap()).collect();
    (i.channels, i.sample_rate, i.bits_per_sample, v)
}

/// PICTURE blocks of a native FLAC file: (picture type, MIME type, image bytes).
fn flac_pictures(path: &Path) -> Vec<(u32, String, Vec<u8>)> {
    let b = std::fs::read(path).unwrap();
    assert_eq!(&b[..4], b"fLaC");
    let be = |o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let (mut o, mut out) = (4, Vec::new());
    loop {
        let (last, kind) = (b[o] & 0x80 != 0, b[o] & 0x7F);
        let len = usize::from(b[o + 1]) << 16 | usize::from(b[o + 2]) << 8 | usize::from(b[o + 3]);
        o += 4;
        if kind == 6 {
            let mime_len = be(o + 4);
            let mime = String::from_utf8(b[o + 8..o + 8 + mime_len].to_vec()).unwrap();
            let p = o + 8 + mime_len;
            let p = p + 4 + be(p) + 16;
            out.push((be(o) as u32, mime, b[p + 4..p + 4 + be(p)].to_vec()));
        }
        o += len;
        if last {
            return out;
        }
    }
}

#[test]
fn ogg_flac_is_written_as_oga_and_decodes_to_the_same_samples() {
    let dir = tempfile::tempdir().unwrap();
    let wav = run_convert(PcmFormat::Wav, 24, 88_200, dir.path());
    let oga = run_convert(PcmFormat::OggFlac, 24, 88_200, dir.path());
    assert_eq!(oga.extension().and_then(|e| e.to_str()), Some("oga"));
    assert_eq!(&std::fs::read(&oga).unwrap()[..4], b"OggS");
    if let Ok(o) = std::process::Command::new("flac").args(["-t", "-s"]).arg(&oga).output() {
        assert!(o.status.success(), "flac -t: {}", String::from_utf8_lossy(&o.stderr));
    }
    let (_, _, w) = wav_samples(&wav);
    let raw = std::process::Command::new("flac")
        .args(["-d", "-s", "-c", "--force-raw-format", "--endian=little", "--sign=signed"])
        .arg(&oga)
        .output();
    if let Ok(raw) = raw {
        assert!(raw.status.success());
        let got: Vec<i32> = raw
            .stdout
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8)
            .collect();
        assert!(got == w, "Ogg FLAC samples differ from WAV samples");
    }
}

#[test]
fn flac_24_is_bit_exact_with_wav() {
    let dir = tempfile::tempdir().unwrap();
    let wav = run_convert(PcmFormat::Wav, 24, 88_200, dir.path());
    let flac = run_convert(PcmFormat::Flac, 24, 88_200, dir.path());
    let (wc, wr, w) = wav_samples(&wav);
    let (fc, fr, fb, f) = flac_samples(&flac);
    assert_eq!((wc, wr), (fc, fr));
    assert_eq!(fb, 24);
    assert_eq!(w.len(), f.len());
    assert!(w == f, "FLAC samples differ from WAV samples");
    assert!(std::fs::read_dir(dir.path())
        .unwrap()
        .all(|e| !e.unwrap().file_name().to_string_lossy().contains("tmp")));
    assert!(std::fs::metadata(&flac).unwrap().len() < std::fs::metadata(&wav).unwrap().len());
}

#[test]
fn flac_16_matches_wav_16_and_is_dithered_24() {
    let dir = tempfile::tempdir().unwrap();
    let w24 = run_convert(PcmFormat::Wav, 24, 88_200, dir.path());
    let w16 = run_convert(PcmFormat::Wav, 16, 88_200, dir.path());
    let f16 = run_convert(PcmFormat::Flac, 16, 88_200, dir.path());
    let (_, _, a) = wav_samples(&w16);
    let (_, _, fb, b) = flac_samples(&f16);
    assert_eq!(fb, 16);
    assert!(a == b, "FLAC 16 differs from WAV 16");
    // 16-bit is the 24-bit signal within dither error (+-2 LSB of 16 bits)
    let (_, _, hi) = wav_samples(&w24);
    assert_eq!(hi.len(), a.len());
    let worst = hi
        .iter()
        .zip(&a)
        .map(|(h, l)| (f64::from(*h) / 256.0 - f64::from(*l)).abs())
        .fold(0.0, f64::max);
    assert!(worst <= 2.0, "worst error {worst} LSB");
}

#[test]
fn flac_hi_res_is_bit_exact_with_wav() {
    for rate in [176_400u32, 352_800] {
        let dir = tempfile::tempdir().unwrap();
        let wav = run_convert(PcmFormat::Wav, 24, rate, dir.path());
        let flac = run_convert(PcmFormat::Flac, 24, rate, dir.path());
        let (wc, wr, w) = wav_samples(&wav);
        let (fc, fr, fb, f) = flac_samples(&flac);
        assert_eq!((wc, wr, fb), (fc, fr, 24));
        assert_eq!(fr, rate);
        assert!(w == f, "FLAC at {rate} Hz differs from WAV");
    }
}

#[test]
fn aiff_has_a_valid_header_and_the_same_samples() {
    let dir = tempfile::tempdir().unwrap();
    let wav = run_convert(PcmFormat::Wav, 24, 176_400, dir.path());
    let aiff = run_convert(PcmFormat::Aiff, 24, 176_400, dir.path());
    let (_, _, w) = wav_samples(&wav);
    let b = std::fs::read(&aiff).unwrap();
    assert_eq!(&b[..4], b"FORM");
    assert_eq!(&b[8..12], b"AIFF");
    assert_eq!(u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize, b.len() - 8);
    assert_eq!(&b[12..16], b"COMM");
    assert_eq!(u16::from_be_bytes(b[20..22].try_into().unwrap()), 2);
    assert_eq!(u16::from_be_bytes(b[26..28].try_into().unwrap()), 24);
    // 176400 = 0x2B110: exponent 16383+17, mantissa 176400 << 46
    assert_eq!(u16::from_be_bytes(b[28..30].try_into().unwrap()), 16383 + 17);
    assert_eq!(u64::from_be_bytes(b[30..38].try_into().unwrap()), 176_400u64 << 46);
    assert_eq!(&b[38..42], b"SSND");
    let frames = u32::from_be_bytes(b[22..26].try_into().unwrap()) as usize;
    assert_eq!(frames * 2, w.len());
    let data = &b[54..];
    let got: Vec<i32> = data
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| i32::from_be_bytes([c[0], c[1], c[2], 0]) >> 8)
        .collect();
    assert!(got == w, "AIFF samples differ from WAV samples");
}

#[test]
fn convert_cancel_removes_temp_files_for_flac() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.path().into(),
        rate_hz: 352_800,
        format: PcmFormat::Flac,
        bits: 16,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    core.cancel(id);
    let j = core.wait(id, T).unwrap();
    if j.state == JobState::Cancelled {
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

fn decode_f64(path: &Path) -> (u32, u32, Vec<f64>) {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    let mss = MediaSourceStream::new(Box::new(std::fs::File::open(path).unwrap()), Default::default());
    let mut fmt = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .unwrap();
    let track = fmt.default_track(TrackType::Audio).unwrap();
    let params = track.codec_params.as_ref().unwrap().audio().unwrap().clone();
    let id = track.id;
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .unwrap();
    let (mut out, mut ch, mut rate) = (Vec::new(), 0, 0);
    while let Some(p) = fmt.next_packet().unwrap() {
        if p.track_id != id {
            continue;
        }
        let b = dec.decode(&p).unwrap();
        ch = b.spec().channels().count() as u32;
        rate = b.spec().rate();
        let mut v = vec![0f64; b.samples_interleaved()];
        b.copy_to_slice_interleaved(&mut v);
        out.extend(v);
    }
    (ch, rate, out)
}

#[test]
fn alac_16_decodes_bit_identical_to_wav_16() {
    let dir = tempfile::tempdir().unwrap();
    let wav = run_convert(PcmFormat::Wav, 16, 88_200, dir.path());
    let m4a = run_convert(PcmFormat::Alac, 16, 88_200, dir.path());
    let (_, _, w) = wav_samples(&wav);
    let (c, r, d) = decode_f64(&m4a);
    assert_eq!((c, r), (2, 88_200));
    assert_eq!(d.len(), w.len());
    let got: Vec<i32> = d.iter().map(|x| (x * 32768.0).round() as i32).collect();
    assert!(got == w, "ALAC samples differ from WAV samples");
    let b = std::fs::read(&m4a).unwrap();
    assert_eq!(&b[4..8], b"ftyp");
}

#[test]
fn alac_24_is_refused_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.path().into(),
        rate_hz: 88_200,
        format: PcmFormat::Alac,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(j.message.contains("16-bit only"));
}

/// A copy of a test DSF with an ID3v2.3 tag (title, artist, album) appended and pointed to.
fn tagged_dsf(dir: &Path) -> PathBuf {
    tagged_dsf_with(dir, false)
}

const FAKE_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0fake-cover-bytes\xFF\xD9";

fn tagged_dsf_with(dir: &Path, cover: bool) -> PathBuf {
    let mut frames = vec![
        text_frame(b"TIT2", "Test Title"),
        text_frame(b"TPE1", "Test Artist"),
        text_frame(b"TALB", "Test Album"),
    ];
    if cover {
        frames.push(cover_frame(b"image/jpeg"));
    }
    dsf_with_frames(dir, 3, &frames)
}

/// An ID3 text frame: its id, and its body in UTF-8 (encoding 3).
fn text_frame(id: &[u8; 4], t: &str) -> ([u8; 4], Vec<u8>) {
    (*id, [&[3u8][..], t.as_bytes()].concat())
}

fn cover_frame(mime: &[u8]) -> ([u8; 4], Vec<u8>) {
    (*b"APIC", [&[0u8][..], mime, b"\0\x03front\0", FAKE_JPEG].concat())
}

/// A copy of a test DSF with an ID3v2.`version` tag (3 or 4) of these frames.
fn dsf_with_frames(dir: &Path, version: u8, frames: &[([u8; 4], Vec<u8>)]) -> PathBuf {
    let mut b = std::fs::read(testdata("test-stereo-dsd64-440hz.dsf")).unwrap();
    assert_eq!(u64::from_le_bytes(b[20..28].try_into().unwrap()), 0, "test file has no tag yet");
    let syncsafe = |n: usize| {
        [
            (n >> 21) as u8 & 0x7f,
            (n >> 14) as u8 & 0x7f,
            (n >> 7) as u8 & 0x7f,
            n as u8 & 0x7f,
        ]
    };
    let mut body = Vec::new();
    for (id, data) in frames {
        body.extend_from_slice(id);
        body.extend(if version == 4 {
            syncsafe(data.len())
        } else {
            (data.len() as u32).to_be_bytes()
        });
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(data);
    }
    let ptr = b.len() as u64;
    b.extend_from_slice(&[b'I', b'D', b'3', version, 0, 0]);
    b.extend(syncsafe(body.len()));
    b.extend(body);
    b[20..28].copy_from_slice(&ptr.to_le_bytes());
    let total = b.len() as u64;
    b[12..20].copy_from_slice(&total.to_le_bytes());
    let p = dir.join("tagged.dsf");
    std::fs::write(&p, b).unwrap();
    p
}

#[test]
fn alac_carries_title_artist_album() {
    use dsdbox_core::engine::tags::read_dsf_tags;
    let dir = tempfile::tempdir().unwrap();
    let src = tagged_dsf(dir.path());
    let t = read_dsf_tags(&src);
    assert_eq!(t.title.as_deref(), Some("Test Title"));
    assert_eq!(t.artist.as_deref(), Some("Test Artist"));
    assert_eq!(t.album.as_deref(), Some("Test Album"));
    let (core, _rx) = Core::new();
    let out = dir.path().join("o");
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: src,
        out_dir: out,
        rate_hz: 88_200,
        format: PcmFormat::Alac,
        bits: 16,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    let b = std::fs::read(&core.results()[0].output).unwrap();
    let has = |needle: &[u8]| b.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"\xA9nam") && has(b"Test Title") && has(b"\xA9ART") && has(b"Test Artist") && has(b"\xA9alb") && has(b"Test Album"));
    // and the file still decodes
    let (c, _, d) = decode_f64(Path::new(&core.results()[0].output));
    assert_eq!(c, 2);
    assert!(!d.is_empty());
}

#[test]
fn analyse_a_dsd_file() {
    let dir = tempfile::tempdir().unwrap();
    let (core, rx) = Core::new();
    let id = core.submit(JobSpec::Analyse(AnalyseSpec {
        input: testdata("test-stereo-dsd64-1khz.dsf"),
        out_dir: dir.path().into(),
        spectrum: true,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Done, "{}", j.message);
    let r = &core.results()[0];
    assert_eq!(r.kind, JobKind::Analyse);
    let v = r.data.as_ref().expect("result carries the analysis");
    for k in ["file", "sha256", "levels", "level_overall", "bands", "spectrum", "name"] {
        assert!(v.get(k).is_some(), "missing key {k}: {v}");
    }
    assert_eq!(v["file"]["channels"], 2);
    assert_eq!(v["file"]["format"], "DSF");
    assert_eq!(v["file"]["rate"], 2_822_400);
    // a 1 kHz tone at about -6 dBFS peak, as the file was made
    let peak = v["level_overall"]["peak_dbfs"].as_f64().unwrap();
    assert!((peak + 6.0).abs() < 0.2, "peak {peak}");
    assert!(v["levels"].as_array().unwrap().len() == 2);
    // the JSON file is written and equals the object
    let text = std::fs::read_to_string(&r.output).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), *v);
    assert!(r.output.ends_with("test-stereo-dsd64-1khz.dsf.analysis.json"));
    let evs: Vec<Event> = rx.try_iter().collect();
    assert!(evs.iter().any(|e| matches!(e, Event::Result(r) if r.data.is_some())));
    // without the spectrum the key is absent
    let id = core.submit(JobSpec::Analyse(AnalyseSpec {
        input: testdata("test-stereo-dsd64-1khz.dsf"),
        out_dir: dir.path().into(),
        spectrum: false,
    }));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    assert!(core.results()[1].data.as_ref().unwrap().get("spectrum").is_none());
}

#[test]
fn analyse_refuses_a_non_dsd_file_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("x.dsf");
    std::fs::write(&bad, b"not a dsf file at all").unwrap();
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Analyse(AnalyseSpec {
        input: bad,
        out_dir: dir.path().into(),
        spectrum: false,
    }));
    let j = core.wait(id, T).unwrap();
    assert_eq!(j.state, JobState::Failed);
    assert!(!j.message.is_empty());
}

#[test]
fn upsample_reads_aiff_and_alac_inputs() {
    let dir = tempfile::tempdir().unwrap();
    for fmt in [PcmFormat::Aiff, PcmFormat::Alac] {
        let src = run_convert(fmt, 16, 88_200, dir.path());
        let out = dir.path().join("up");
        let (core, _rx) = Core::new();
        let id = core.submit(JobSpec::Upsample(UpsampleSpec {
            // both inputs have the same stem, so the second output is the first one's name: replace it
            existing: dsdbox_core::Existing::Replace,
            input: src.clone(),
            out_dir: out.clone(),
            mult: 128,
            container: DsdContainer::Dsf,
            low_pass: Default::default(),
            gain_db: UPSAMPLE_GAIN_DB,
            order: UPSAMPLE_ORDER,
        }));
        let j = core.wait(id, T).unwrap();
        assert_eq!(j.state, JobState::Done, "{fmt:?}: {}", j.message);
        let o = core.results().last().unwrap().output.clone();
        assert!(
            o.contains(&format!("{}-DSD128.dsf", src.file_stem().unwrap().to_string_lossy())),
            "{o:?}"
        );
        assert_eq!(&std::fs::read(&o).unwrap()[..4], b"DSD ");
        assert!(std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains("tmp")));
    }
}

#[test]
fn flac_carries_tags_and_cover() {
    let dir = tempfile::tempdir().unwrap();
    let src = tagged_dsf_with(dir.path(), true);
    let (core, _rx) = Core::new();
    let id = core.submit(JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input: src,
        out_dir: dir.path().join("o"),
        rate_hz: 88_200,
        format: PcmFormat::Flac,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    }));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    let out = core.results().last().unwrap().output.clone();
    let mut r = claxon::FlacReader::open(&out).unwrap();
    assert_eq!(r.get_tag("TITLE").collect::<Vec<_>>(), ["Test Title"]);
    assert_eq!(r.get_tag("ARTIST").collect::<Vec<_>>(), ["Test Artist"]);
    assert_eq!(r.get_tag("ALBUM").collect::<Vec<_>>(), ["Test Album"]);
    // the front-cover picture block is in the file with the image bytes
    let pics = flac_pictures(Path::new(&out));
    assert_eq!(pics.len(), 1);
    assert_eq!(pics[0].0, 3, "front cover");
    assert_eq!(pics[0].1, "image/jpeg");
    assert_eq!(pics[0].2, FAKE_JPEG);
    // audio is still intact
    assert!(r.samples().count() > 1000);
}

/// Tags and covers that libFLAC refuses must not fail the conversion: what it cannot hold is changed or left out, the
/// audio and the other tags are written. To FLAC and to Ogg FLAC.
#[test]
fn tags_that_flac_cannot_hold_do_not_fail_the_conversion() {
    const LONG_TITLE: &[u8] = &[b'a'; 1000];
    let album = || text_frame(b"TALB", "Test Album");
    let cases = [
        // ID3v2.4 separates several artists with a NUL: one comment each
        (
            "two artists",
            vec![text_frame(b"TPE1", "First\0Second"), album()],
            vec!["ARTIST=First", "ARTIST=Second"],
            None,
        ),
        (
            "U+FFFF in the title",
            vec![text_frame(b"TIT2", "Ti\u{FFFF}tle"), album()],
            vec!["TITLE=Ti\u{FFFD}tle"],
            None,
        ),
        (
            "a cover type that is not ASCII",
            vec![text_frame(b"TIT2", "Test Title"), album(), cover_frame(b"image/jp\xE9g")],
            vec!["TITLE=Test Title"],
            Some(FAKE_JPEG),
        ),
        // Close to the 4 MiB that the tag reader accepts: the values are limited in number and in total size
        // (issue 181), and `core.wait` below bounds the time.
        (
            "two million titles",
            vec![text_frame(b"TIT2", &"a\0".repeat((4 << 20) / 2 - 100)), album()],
            vec!["TITLE=a"],
            None,
        ),
        (
            "a title of 4 MiB",
            vec![text_frame(b"TIT2", &"a".repeat((4 << 20) - 200)), album()],
            vec![],
            Some(LONG_TITLE),
        ),
    ];
    for (what, frames, comments, left_out) in cases {
        for format in [PcmFormat::Flac, PcmFormat::OggFlac] {
            let dir = tempfile::tempdir().unwrap();
            let (core, _rx) = Core::new();
            let id = core.submit(JobSpec::Convert(ConvertSpec {
                existing: Default::default(),
                input: dsf_with_frames(dir.path(), 4, &frames),
                out_dir: dir.path().join("o"),
                rate_hz: 88_200,
                format,
                bits: 24,
                low_pass: Default::default(),
                gain_db: 0,
            }));
            let j = core.wait(id, T).unwrap();
            assert_eq!(j.state, JobState::Done, "{what}, {format:?}: {}", j.message);
            let out = core.results().last().unwrap().output.clone();
            let b = std::fs::read(&out).unwrap();
            let has = |x: &[u8]| b.windows(x.len()).any(|w| w == x);
            // the length before each comment proves that it is a comment of its own
            for c in comments.iter().chain(&["ALBUM=Test Album"]) {
                let entry = [&(c.len() as u32).to_le_bytes()[..], c.as_bytes()].concat();
                assert!(has(&entry), "{what}, {format:?}: no comment {c}");
            }
            if let Some(image) = left_out {
                assert!(!has(image), "{what}, {format:?}: what FLAC cannot hold is in the file");
            }
            match std::process::Command::new("flac").args(["-t", "-s"]).arg(&out).output() {
                Ok(t) => assert!(t.status.success(), "{what}, {format:?}: {}", String::from_utf8_lossy(&t.stderr)),
                Err(_) => assert!(
                    std::env::var("DSDTB_REQUIRE_FLAC").map(|v| v != "1").unwrap_or(true),
                    "flac is required"
                ),
            }
        }
    }
}

#[test]
fn an_existing_output_is_skipped_replaced_or_kept_as_the_user_chose() {
    use dsdbox_core::{Existing, Summary};
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let spec = |existing| ConvertSpec {
        existing,
        input: testdata("test-stereo-dsd64-1khz.dsf"),
        out_dir: dir.path().into(),
        rate_hz: 88_200,
        format: PcmFormat::Wav,
        bits: 24,
        low_pass: Default::default(),
        gain_db: 0,
    };
    let run = |existing| {
        let id = core.submit(JobSpec::Convert(spec(existing)));
        assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
        let r = core.results().into_iter().find(|r| r.id == id).unwrap();
        let s: Summary = serde_json::from_value(r.data.clone().unwrap()).unwrap();
        (r, s)
    };
    let (r, s) = run(Existing::Skip);
    assert_eq!((s.written, s.skipped, s.replaced), (1, 0, 0));
    let out = PathBuf::from(&r.output);
    std::fs::write(&out, b"mine").unwrap();
    // the check the GUI makes before it asks
    let chk = core.check_existing(&[JobSpec::Convert(spec(Existing::Skip))]).unwrap();
    assert_eq!((chk.total, chk.existing), (1, 1));
    // skip leaves the file alone and says so
    let (r, s) = run(Existing::Skip);
    assert_eq!((s.written, s.skipped, s.replaced), (0, 1, 0));
    assert!(r.outputs.is_empty());
    assert_eq!(std::fs::read(&out).unwrap(), b"mine");
    // keep both writes "name (2)" next to it
    let (r, s) = run(Existing::KeepBoth);
    assert_eq!((s.written, s.skipped, s.replaced), (1, 0, 0));
    assert!(r.output.ends_with(" (2).wav"), "{}", r.output);
    assert_eq!(std::fs::read(&out).unwrap(), b"mine");
    // replace overwrites it
    let (_, s) = run(Existing::Replace);
    assert_eq!((s.written, s.skipped, s.replaced), (0, 0, 1));
    assert_eq!(&std::fs::read(&out).unwrap()[..4], b"RIFF");
}

#[test]
fn inputs_with_one_name_get_files_of_their_own() {
    use dsdbox_core::{Existing, Summary};
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let inputs = ["[SACD]", "[SACD 5.1]"].map(|album| {
        let input = dir.path().join(album).join("01 - First.dsf");
        std::fs::create_dir_all(input.parent().unwrap()).unwrap();
        std::fs::copy(testdata("test-stereo-dsd64-1khz.dsf"), &input).unwrap();
        input
    });
    let specs = |upsample: bool, existing: Existing| {
        inputs.clone().map(|input| {
            if upsample {
                JobSpec::Upsample(UpsampleSpec {
                    input,
                    out_dir: out.clone(),
                    mult: 128,
                    container: Default::default(),
                    existing,
                    low_pass: Default::default(),
                    gain_db: dsdbox_core::UPSAMPLE_GAIN_DB,
                    order: dsdbox_core::UPSAMPLE_ORDER,
                })
            } else {
                let mut s = convert_spec(input, &out, PcmFormat::Wav, 24);
                if let JobSpec::Convert(c) = &mut s {
                    c.existing = existing;
                }
                s
            }
        })
    };
    for (upsample, names) in [
        (false, ["01 - First-88200.wav", "01 - First-88200 (2).wav"]),
        (true, ["01 - First-DSD128.dsf", "01 - First-DSD128 (2).dsf"]),
    ] {
        let run = |core: &Core, existing| {
            let ids = specs(upsample, existing).map(|s| core.submit(s));
            ids.map(|id| {
                assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
                let r = core.results().into_iter().find(|r| r.id == id).unwrap();
                let s: Summary = serde_json::from_value(r.data.unwrap()).unwrap();
                (r.outputs, (s.written, s.skipped, s.replaced))
            })
        };
        let files = names.map(|n| vec![out.join(n).display().to_string()]);
        let (core, _rx) = Core::new();
        let [first, second] = run(&core, Existing::Skip);
        assert_eq!(first, (files[0].clone(), (1, 0, 0)));
        assert_eq!(second, (files[1].clone(), (1, 0, 0)));
        // a later run finds both, and says so before it starts
        let (core, _rx) = Core::new();
        let chk = core.check_existing(&specs(upsample, Existing::Skip)).unwrap();
        assert_eq!((chk.total, chk.existing), (2, 2));
        assert_eq!(core.estimate(&specs(upsample, Existing::Skip)).bytes, 0);
        assert_eq!(run(&core, Existing::Skip).map(|r| r.1), [(0, 1, 0); 2]);
        // and replaces each file by its own input
        let [first, second] = run(&core, Existing::Replace);
        assert_eq!(first, (files[0].clone(), (0, 0, 1)));
        assert_eq!(second, (files[1].clone(), (0, 0, 1)));
    }
}

fn convert_spec(input: PathBuf, out_dir: &Path, format: PcmFormat, bits: u32) -> JobSpec {
    JobSpec::Convert(ConvertSpec {
        existing: Default::default(),
        input,
        out_dir: out_dir.into(),
        rate_hz: 88_200,
        format,
        bits,
        low_pass: Default::default(),
        gain_db: 0,
    })
}

#[test]
fn one_job_runs_at_a_time_whatever_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let (core, rx) = Core::new();
    let one = core.submit(convert_spec(
        testdata("test-stereo-dsd64-1khz.dsf"),
        dir.path(),
        PcmFormat::Flac,
        24,
    ));
    let two = core.submit(JobSpec::Upsample(UpsampleSpec {
        existing: Default::default(),
        input: testdata("test-stereo-dsd64-440hz.dsf"),
        out_dir: dir.path().into(),
        mult: 128,
        container: DsdContainer::Dsf,
        low_pass: Default::default(),
        gain_db: UPSAMPLE_GAIN_DB,
        order: UPSAMPLE_ORDER,
    }));
    let three = core.submit(convert_spec(
        testdata("test-stereo-dsd64-440hz.dsf"),
        dir.path(),
        PcmFormat::Wav,
        24,
    ));
    for id in [one, two, three] {
        assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    }
    // results are sent in the order of the queue, and no job starts before the one ahead has finished
    let mut running = None;
    let mut order = vec![];
    for e in rx.try_iter() {
        let Event::Job(j) = e else { continue };
        if j.state == JobState::Running {
            assert!(running.is_none() || running == Some(j.id), "{} started while {running:?} ran", j.id);
            running = Some(j.id);
        } else if j.state.is_finished() {
            order.push(j.id);
            running = None;
        }
    }
    assert_eq!(order, [one, two, three]);
}

#[test]
fn a_cancelled_conversion_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let first = core.submit(convert_spec(testdata("test-stereo-dsd64-1khz.dsf"), dir.path(), PcmFormat::Wav, 24));
    let id = core.submit(convert_spec(
        testdata("test-stereo-dsd64-440hz.dsf"),
        dir.path(),
        PcmFormat::Wav,
        24,
    ));
    core.cancel(id);
    assert_eq!(core.job(id).unwrap().state, JobState::Cancelled);
    let again = core.retry(id).expect("a cancelled job can be retried");
    assert!(core.job(id).is_none());
    assert_eq!(core.wait(again, T).unwrap().state, JobState::Done);
    assert_eq!(core.wait(first, T).unwrap().state, JobState::Done);
    assert!(core.retry(again).is_none(), "a finished job is not run again");
}

#[test]
fn space_and_time_are_known_before_the_start() {
    let dir = tempfile::tempdir().unwrap();
    // the folder does not exist yet: the disk that will hold it is asked
    let out = dir.path().join("new").join("folder");
    let (core, _rx) = Core::new();
    let spec = convert_spec(testdata("test-stereo-dsd64-1khz.dsf"), &out, PcmFormat::Wav, 24);
    let c = core.check_start(std::slice::from_ref(&spec));
    assert!(!out.exists(), "a check creates nothing");
    assert!(c.enough && c.free_bytes.unwrap() > 0, "{c:?}");
    assert!(c.seconds.is_none());
    assert!(c.text.contains("The time is estimated once"), "{}", c.text);
    let id = core.submit(spec.clone());
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    // the size given is an upper bound, and not a wild one
    let written = std::fs::metadata(&core.results()[0].output).unwrap().len();
    let margin = 16 << 20;
    assert!(
        c.need_bytes >= written && c.need_bytes - margin < written * 11 / 10,
        "{} for {written}",
        c.need_bytes
    );
    // written again, now that the speed is known
    let mut again = spec;
    if let JobSpec::Convert(c) = &mut again {
        c.existing = dsdbox_core::Existing::Replace;
    }
    let c = core.check_start(&[again]);
    assert!(c.seconds.unwrap() > 0.0);
    assert!(c.text.contains("Time: about "), "{}", c.text);
    // another preset has no estimate yet
    let flac = convert_spec(testdata("test-stereo-dsd64-1khz.dsf"), &out, PcmFormat::Flac, 24);
    assert!(core.check_start(&[flac]).seconds.is_none());
}

#[test]
fn the_check_before_the_start_leaves_out_files_that_will_be_skipped() {
    use dsdbox_core::Existing;
    let dir = tempfile::tempdir().unwrap();
    let (core, _rx) = Core::new();
    let spec = |name: &str, existing| {
        let mut s = convert_spec(testdata(name), dir.path(), PcmFormat::Wav, 24);
        if let JobSpec::Convert(c) = &mut s {
            c.existing = existing;
        }
        s
    };
    let (there, new) = ("test-stereo-dsd64-1khz.dsf", "test-stereo-dsd64-440hz.dsf");
    let id = core.submit(spec(there, Existing::Skip));
    assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
    // nothing to write: no size, no time, no warning
    let c = core.check_start(&[spec(there, Existing::Skip)]);
    assert!(c.enough && c.need_bytes == 0 && c.seconds.is_none(), "{c:?}");
    assert_eq!(c.text, "1 file is already there and not counted.");
    // next to a new file only the new one counts
    let alone = core.check_start(&[spec(new, Existing::Skip)]);
    let both = core.check_start(&[spec(there, Existing::Skip), spec(new, Existing::Skip)]);
    assert!(alone.need_bytes > 0);
    assert_eq!(both.need_bytes, alone.need_bytes);
    assert!(both.text.ends_with(" 1 file is already there and not counted."), "{}", both.text);
    // a file that is written again, or next to the old one, counts
    for existing in [Existing::Replace, Existing::KeepBoth] {
        let c = core.check_start(&[spec(there, existing)]);
        assert!(c.need_bytes > 0 && !c.text.contains("not counted"), "{c:?}");
    }
}

fn dff_chunk(id: &[u8; 4], size: u64, body: &[u8]) -> Vec<u8> {
    [&id[..], &size.to_be_bytes()[..], body].concat()
}

/// A small stereo DSD64 DFF file with an extra chunk of the given size before `PROP` and one as the first
/// property inside it. Both have an empty body, so 0 is the only honest size.
fn dff_with_extra_chunks(outer: u64, inner: u64) -> Vec<u8> {
    let prop = [
        b"SND ".to_vec(),
        dff_chunk(b"XXXX", inner, &[]),
        dff_chunk(b"FS  ", 4, &2_822_400u32.to_be_bytes()),
        dff_chunk(b"CHNL", 10, b"\x00\x02SLFTSRGT"),
        dff_chunk(b"CMPR", 4, b"DSD "),
    ]
    .concat();
    let form = [
        b"DSD ".to_vec(),
        dff_chunk(b"XXXX", outer, &[]),
        dff_chunk(b"PROP", prop.len() as u64, &prop),
        dff_chunk(b"DSD ", 8192, &[0x69; 8192]),
    ]
    .concat();
    dff_chunk(b"FRM8", form.len() as u64, &form)
}

/// A chunk size that takes a 64-bit file position back to the start of its own chunk must not hold up the check
/// or the job. An unchecked reader panics with overflow checks (the dev profile, which CI tests) and loops for ever
/// without them (the release profile).
#[test]
fn a_dff_chunk_size_that_wraps_around_is_refused() {
    const WRAPS: u64 = 0xFFFF_FFFF_FFFF_FFF4; // -12, the length of a chunk header
    let dir = tempfile::tempdir().unwrap();
    let check = |name: &str, bytes: Vec<u8>| {
        let input = dir.path().join(name);
        std::fs::write(&input, bytes).unwrap();
        let spec = convert_spec(input, &dir.path().join("out"), PcmFormat::Wav, 24);
        let (core, _rx) = Core::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let (c, s) = (core.clone(), spec.clone());
        std::thread::spawn(move || tx.send(c.check_start(&[s])));
        let start = rx.recv_timeout(T).unwrap_or_else(|_| panic!("{name}: check_start did not return"));
        (core, spec, start)
    };
    // the same file with honest sizes is read, so it is the size alone that is refused below
    let (_, _, start) = check("good.dff", dff_with_extra_chunks(0, 0));
    assert!(start.need_bytes > 0, "{start:?}");
    for (name, bytes) in [
        ("outer.dff", dff_with_extra_chunks(WRAPS, 0)),
        ("prop.dff", dff_with_extra_chunks(0, WRAPS)),
    ] {
        let (core, spec, start) = check(name, bytes);
        assert!(start.enough && start.need_bytes == 0, "{name}: {start:?}");
        let id = core.submit(spec);
        let j = core.wait(id, T).unwrap_or_else(|| panic!("{name}: the job is lost"));
        assert_eq!(j.state, JobState::Failed, "{name}: {}", j.message);
        assert!(
            matches!(&core.results()[0].outcome, Outcome::Failed(m) if m.contains("runs past")),
            "{name}"
        );
    }
}

#[test]
fn a_converted_file_can_be_measured() {
    let dir = tempfile::tempdir().unwrap();
    let mut peaks = vec![];
    for (format, bits) in [
        (PcmFormat::Wav, 24),
        (PcmFormat::Flac, 24),
        (PcmFormat::OggFlac, 24),
        (PcmFormat::Aiff, 24),
        (PcmFormat::Alac, 16),
    ] {
        let (core, _rx) = Core::new();
        let id = core.submit(convert_spec(testdata("test-stereo-dsd64-1khz.dsf"), dir.path(), format, bits));
        assert_eq!(core.wait(id, T).unwrap().state, JobState::Done);
        let id = core.submit(JobSpec::Analyse(AnalyseSpec {
            input: core.results()[0].output.clone().into(),
            out_dir: dir.path().into(),
            spectrum: true,
        }));
        let j = core.wait(id, T).unwrap();
        assert_eq!(j.state, JobState::Done, "{format:?}: {}", j.message);
        let v = core.results()[1].data.clone().unwrap();
        assert_eq!(v["file"]["rate"], 88_200);
        assert_eq!(v["file"]["channels"], 2);
        assert_eq!(v["levels"].as_array().unwrap().len(), 2);
        assert!(v["level_overall"].get("peak_db_sacd").is_none());
        assert!(v["not_run"]["spectrum"].is_string());
        // the crest factor of a sine is 3.01 dB
        let crest = v["levels"][0]["crest_db"].as_f64().unwrap();
        assert!((2.5..4.0).contains(&crest), "{format:?}: crest {crest}");
        peaks.push(v["level_overall"]["peak_dbfs"].as_f64().unwrap());
    }
    // the same audio gives the same level in every format
    assert!(peaks.iter().all(|p| (p - peaks[0]).abs() < 0.02), "{peaks:?}");
}

/// A 32-bit float WAV with exactly this header rate and channel count.
fn float_wav(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
    let data = samples.len() as u32 * 4;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(3u16.to_le_bytes()); // IEEE float
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend(rate.wrapping_mul(u32::from(channels) * 4).to_le_bytes());
    b.extend((channels * 4).to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    b.extend(samples.iter().flat_map(|x| x.to_le_bytes()));
    b
}

#[test]
fn analyse_refuses_a_wav_the_statistics_cannot_handle() {
    let dir = tempfile::tempdir().unwrap();
    let analyse = |name: &str, bytes: Vec<u8>| {
        let input = dir.path().join(name);
        std::fs::write(&input, bytes).unwrap();
        let (core, _rx) = Core::new();
        let id = core.submit(JobSpec::Analyse(AnalyseSpec {
            input,
            out_dir: dir.path().into(),
            spectrum: false,
        }));
        let state = core.wait(id, T).unwrap().state;
        (state, core.results()[0].outcome.clone())
    };
    // 10 s at 1 kHz: three full blocks, so the dynamic range is sorted
    let good = vec![0.5f32; 10_000];
    let with = |x: f32| {
        let mut s = good.clone();
        s[5_000] = x;
        s
    };
    // the same file with an honest header and samples is measured, also at the highest rate
    for rate in [1_000, 1_536_000] {
        let (state, outcome) = analyse("good.wav", float_wav(rate, 1, &good));
        assert_eq!(state, JobState::Done, "{rate} Hz: {outcome:?}");
    }
    for (name, bytes, says) in [
        ("rate-0.wav", float_wav(0, 1, &good), "sample rate is 0 Hz"),
        ("rate-high.wav", float_wav(1_536_001, 1, &good), "sample rate is 1536001 Hz"),
        ("rate-max.wav", float_wav(u32::MAX, 1, &good), "sample rate is 4294967295 Hz"),
        ("channels-0.wav", float_wav(1_000, 0, &good), "channel"),
        ("nan.wav", float_wav(1_000, 1, &with(f32::NAN)), "not numbers"),
        ("inf.wav", float_wav(1_000, 1, &with(f32::INFINITY)), "infinite"),
    ] {
        let (state, outcome) = analyse(name, bytes);
        assert_eq!(state, JobState::Failed, "{name}");
        assert!(matches!(&outcome, Outcome::Failed(m) if m.contains(says)), "{name}: {outcome:?}");
    }
}

/// An 8-bit AIFF at 44.1 kHz with exactly this header channel count and ten frames of silence.
fn silent_aiff(channels: u16) -> Vec<u8> {
    const FRAMES: u32 = 10;
    let data = u32::from(channels) * FRAMES;
    let pad = data % 2;
    let mut b = b"FORM".to_vec();
    b.extend((4 + 8 + 18 + 8 + 8 + data + pad).to_be_bytes());
    b.extend(b"AIFFCOMM");
    b.extend(18u32.to_be_bytes());
    b.extend(channels.to_be_bytes());
    b.extend(FRAMES.to_be_bytes());
    b.extend(8u16.to_be_bytes());
    b.extend([0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]); // 44100 as an 80-bit float
    b.extend(b"SSND");
    b.extend((8 + data).to_be_bytes());
    b.extend([0; 8]); // offset, block size
    b.resize(b.len() + (data + pad) as usize, 0);
    b
}

#[test]
fn analyse_refuses_an_aiff_with_too_many_channels() {
    let dir = tempfile::tempdir().unwrap();
    for (channels, ok) in [(8, true), (9, false), (4_000, false)] {
        let input = dir.path().join(format!("{channels}.aiff"));
        std::fs::write(&input, silent_aiff(channels)).unwrap();
        let (core, _rx) = Core::new();
        let id = core.submit(JobSpec::Analyse(AnalyseSpec {
            input,
            out_dir: dir.path().into(),
            spectrum: false,
        }));
        let state = core.wait(id, T).unwrap().state;
        let outcome = core.results()[0].outcome.clone();
        if ok {
            assert_eq!(state, JobState::Done, "{channels} channels: {outcome:?}");
        } else {
            assert_eq!(state, JobState::Failed, "{channels} channels");
            let says = format!("The file says it has {channels} channels");
            assert!(matches!(&outcome, Outcome::Failed(m) if m.contains(&says)), "{outcome:?}");
        }
    }
}
