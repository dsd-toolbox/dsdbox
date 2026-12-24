//! `dsdbox copy`, `dsdbox info`, `dsdbox isrc-submit` and the hidden `dsdbox ps3sim`: the user-facing commands of the former
//! `dsdbox-sacd` command line, on the sacd library.

use super::args::{CopyArgs, InfoArgs, IsrcArgs, Ps3simArgs};
use super::prompt;
use dsdbox_sacd::event::Event;
use dsdbox_sacd::text::for_terminal;
use dsdbox_sacd::{copy, from_spec, read_info, Areas, CancelToken, Container, DiscSource, Error, Options, Want};
use std::io::Write;
use std::path::PathBuf;

/// A PS3 can be written `ps3://HOST[:PORT]` (port 2002 by default) as well as `HOST:PORT`.
pub fn normalise_spec(spec: &str) -> String {
    match spec.strip_prefix("ps3://") {
        Some(rest) => {
            let rest = rest.trim_end_matches('/');
            if rest.contains(':') {
                rest.to_string()
            } else {
                format!("{rest}:2002")
            }
        }
        None => spec.to_string(),
    }
}

/// Writes characters that can control a terminal (DEL, C1, bidi and other invisible ones) as JSON `\\uXXXX` escapes, so
/// that printing the document to a terminal cannot act on them. The decoded JSON value is unchanged.
fn escape_invisible(json: &str) -> String {
    let mut o = String::with_capacity(json.len());
    for c in json.chars() {
        if c as u32 >= 0x7f && dsdbox_sacd::text::is_invisible(c) {
            let mut b = [0u16; 2];
            for u in c.encode_utf16(&mut b) {
                o.push_str(&format!("\\u{u:04x}"));
            }
        } else {
            o.push(c);
        }
    }
    o
}

pub fn info(a: InfoArgs) -> i32 {
    let (json, images) = (a.json, a.images);
    let mut rc = 0;
    let mut out = Vec::new();
    for given in &images {
        let spec = &normalise_spec(given);
        let src = from_spec(spec);
        let cancel = CancelToken::new();
        let mut sink = |_: Event| {};
        let dir = std::env::temp_dir();
        let r: Result<serde_json::Value, String> = src
            .open(
                Want::Toc,
                &mut dsdbox_sacd::source::Ctx {
                    cancel: &cancel,
                    events: &mut sink,
                    workdir: &dir,
                },
            )
            .map_err(|e| e.to_string())
            .and_then(|o| {
                if json {
                    // `path` is the argument as given, not the normalised form used to open it.
                    dsdbox_sacd::info_json::read_document(given, &o.image)
                        .map_err(|e| e.to_string())
                        .and_then(|d| serde_json::to_value(d).map_err(|e| e.to_string()))
                } else {
                    read_info(&o.image).map_err(|e| e.to_string()).map(|i| {
                        print_info(spec, &i);
                        serde_json::Value::Null
                    })
                }
            });
        match r {
            Ok(v) => {
                if json {
                    out.push(v);
                }
            }
            Err(e) => {
                eprintln!("{}: {}", for_terminal(spec), for_terminal(&e));
                rc = 1;
            }
        }
    }
    if json {
        // One image given: its document, or nothing on standard output when it cannot be read. Several given:
        // an array of the documents that could be read, in the order given (possibly empty).
        if images.len() == 1 {
            if let Some(v) = out.pop() {
                println!("{}", escape_invisible(&serde_json::to_string_pretty(&v).unwrap_or_default()));
            }
        } else {
            println!(
                "{}",
                escape_invisible(&serde_json::to_string_pretty(&serde_json::Value::Array(out)).unwrap_or_default())
            );
        }
    }
    rc
}

fn print_info(path: &str, d: &dsdbox_sacd::DiscInfo) {
    let t = |s: &str| for_terminal(s);
    println!("== {}", t(path));
    let title = if d.disc_title.is_empty() { &d.album_title } else { &d.disc_title };
    let artist = if d.disc_artist.is_empty() {
        &d.album_artist
    } else {
        &d.disc_artist
    };
    println!("Disc:      {} - {}", t(artist), t(title));
    println!(
        "  version {}  hybrid={}  set {}/{}  date {}",
        d.version, d.hybrid, d.set_number, d.set_size, d.date
    );
    if !d.catalog_number.is_empty() {
        println!("  catalog   {}", t(&d.catalog_number));
    }
    for a in &d.areas {
        let total = a.playtime_frames;
        println!(
            "Area {}: {}, {}, {} tracks, {:02}:{:02}:{:02}",
            a.area,
            a.layout,
            a.coding,
            a.tracks.len(),
            total / 4500,
            total / 75 % 60,
            total % 75
        );
        for tr in &a.tracks {
            let f = tr.duration_frames;
            let who = if tr.performer.is_empty() {
                String::new()
            } else {
                format!(" [{}]", t(&tr.performer))
            };
            println!(
                "  {:2}. {:02}:{:02}:{:02}  {}{who}",
                tr.number,
                f / 4500,
                f / 75 % 60,
                f % 75,
                t(&tr.title)
            );
        }
    }
    for w in &d.warnings {
        println!("  warning: {w}");
    }
}

pub fn copy_discs(a: CopyArgs) -> i32 {
    let Some(container) = Container::parse(&a.format) else {
        eprintln!("dsdbox copy: format {:?} is not available here (dsf, dff, dff-dst)", a.format);
        return 2;
    };
    let Some(areas) = Areas::parse(if a.area == "multi" { "multichannel" } else { &a.area }) else {
        eprintln!("dsdbox copy: --area is stereo, multichannel (multi) or both");
        return 2;
    };
    let mut o = Options {
        container,
        output_dir: a.out.clone().unwrap_or_else(dsdbox_core::default_output_dir),
        areas,
        ..Options::default()
    };
    if let Some(v) = a.dir_template {
        o.dir_template = v;
    }
    if let Some(v) = a.file_template {
        o.file_template = v;
    }
    if let Some(v) = a.stereo_edition {
        o.stereo_edition = v;
    }
    if let Some(v) = a.multichannel_edition {
        o.multichannel_edition = v;
    }
    if let Some(v) = a.encoder {
        o.encoder = v;
    }
    if let Some(t) = &a.tracks {
        match t.split(',').map(|s| s.trim().parse::<u32>()).collect::<Result<Vec<_>, _>>() {
            Ok(v) => o.tracks = v,
            Err(_) => {
                eprintln!("dsdbox copy: --tracks is a list of numbers like 1,4,5");
                return 2;
            }
        }
    }
    if let Some(d) = &a.disc {
        match d
            .split_once('/')
            .and_then(|(n, m)| Some((n.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))
        {
            Some(nm) => o.disc = Some(nm),
            None => {
                eprintln!("dsdbox copy: --disc must be N/M with 1 <= N <= M, got {d:?}");
                return 2;
            }
        }
    }
    o.pauses = a.pauses;
    o.allow_silence = a.allow_silence;
    o.salvage = a.salvage;
    o.exact = a.exact;
    o.musicbrainz = !a.no_musicbrainz;
    o.mb_release = a.mb_release.clone();
    o.mb_text_search = a.mb_text_search;
    o.cover = !a.no_cover;
    o.cover_size = a.cover_size.clone();
    o.cover_file = a.cover_file.clone();
    if let Some(dir) = &a.mb_replay {
        match dsdbox_sacd::musicbrainz::Replay::from_dir(dir) {
            Ok(r) => o.fetch = Some(dsdbox_sacd::extract::FetchHandle(std::sync::Arc::new(r))),
            Err(e) => {
                eprintln!("dsdbox copy: --mb-replay {}: {e}", dir.display());
                return 2;
            }
        }
    } else if let Some(dir) = &a.mb_record {
        o.fetch = Some(dsdbox_sacd::extract::FetchHandle(std::sync::Arc::new(
            dsdbox_sacd::musicbrainz::Recorder {
                inner: dsdbox_sacd::musicbrainz::Live::new(),
                dir: dir.clone(),
            },
        )));
    }
    o.seek_min_gap = a.seek_min_gap;
    o.overwrite = a.overwrite;
    o.portable_names = a.portable_names;
    o.id3_version = a.id3_version;
    o.dry_run = a.dry_run;
    let json = a.json;
    if let Some(j) = a.jobs {
        std::env::set_var("RAYON_NUM_THREADS", j.to_string());
    }
    let mut rc = 0;
    for spec in &a.images {
        let spec = &normalise_spec(spec);
        let src = from_spec(spec);
        let cancel = CancelToken::new();
        let mut last_pct = -1i64;
        let mut on = |e: Event| {
            if json {
                println!("{}", e.to_json());
                let _ = std::io::stdout().flush();
            } else {
                human(&e, &mut last_pct);
            }
        };
        match copy(src.as_ref(), &o, &cancel, &mut on) {
            Ok(rep) => {
                if o.dry_run {
                    for p in &rep.planned {
                        println!(
                            "  {:02}:{:02}:{:02}  {}",
                            p.frames / 4500,
                            p.frames / 75 % 60,
                            p.frames % 75,
                            for_terminal(&p.path.display().to_string())
                        );
                    }
                }
                let c = rep.exit_code();
                if c == 3 {
                    eprintln!(
                        "WARNING: salvage: {} is damaged: {} gap(s) in all (listed above); the files written hold silence or filler there",
                        for_terminal(spec),
                        rep.gaps.len()
                    );
                }
                rc = if rc == 1 || c == 1 { 1 } else { rc.max(c) };
            }
            Err(Error::Cancelled) => {
                eprintln!("cancelled");
                return 130;
            }
            Err(e) => {
                if json {
                    println!("{}", serde_json::json!({"event": "error", "message": e.to_string()}));
                } else {
                    eprintln!("{}: {}", for_terminal(spec), for_terminal(&e.to_string()));
                }
                rc = 1;
            }
        }
    }
    rc
}

fn human(e: &Event, last: &mut i64) {
    match e {
        Event::Network {
            stage,
            done_sectors,
            total_sectors,
        } => {
            if *total_sectors > 0 {
                eprint!(
                    "\r  network copy: {:5.1}%  {stage}",
                    *done_sectors as f64 * 100.0 / *total_sectors as f64
                );
            }
        }
        Event::Plan { area, tracks, dirs } => eprintln!("{area}: {tracks} tracks -> {}", dirs.join(", ")),
        Event::TrackStart { .. } => {}
        Event::Progress { percent, message, .. } => {
            let p = *percent as i64;
            if p != *last && *percent < 100.0 {
                *last = p;
                eprint!("\r{message}: {p:3}%");
            }
        }
        Event::TrackDone {
            number,
            path,
            missing_frames,
            invalid_frames,
            ..
        } => {
            let w = if *missing_frames + *invalid_frames > 0 {
                format!("  WARNING {missing_frames} missing frames, {invalid_frames} DST errors")
            } else {
                String::new()
            };
            eprintln!("\r  {number:2} {}{w}", for_terminal(path));
        }
        Event::Skipped { number, path, reason } => eprintln!("  {number:2} skipped {}: {reason}", for_terminal(path)),
        Event::Gap { gap } => eprintln!("salvage: gap at {}", gap.describe()),
        Event::Note { message } => eprintln!("{}", for_terminal(message)),
        Event::Warning { message } => eprintln!("warning: {}", for_terminal(message)),
        Event::Done { files, failed, .. } => eprintln!(
            "done: {files} file(s){}",
            if *failed > 0 { format!(", {failed} failed") } else { String::new() }
        ),
    }
}

pub fn ps3sim(a: Ps3simArgs) -> i32 {
    let Ps3simArgs {
        image,
        listen,
        rate,
        latency,
    } = a;
    let image = image.as_path();
    use dsdbox_sacd::ps3::sim::{SimOptions, Simulator};
    let areas = match dsdbox_sacd::source::IsoSource(image.to_path_buf())
        .open(
            Want::Toc,
            &mut dsdbox_sacd::source::Ctx {
                cancel: &CancelToken::new(),
                events: &mut |_| {},
                workdir: &std::env::temp_dir(),
            },
        )
        .and_then(|o| dsdbox_sacd::source::open_disc(&o.image))
    {
        Ok(d) => d
            .toc()
            .areas
            .iter()
            .take(2)
            .map(|a| (i64::from(a.audio_start_lsn), i64::from(a.audio_end_lsn)))
            .collect::<Vec<_>>(),
        Err(e) => {
            eprintln!("{}: {e}", image.display());
            return 1;
        }
    };
    let mut o = SimOptions::new(image);
    o.bind = listen;
    o.areas = areas;
    o.rate = rate;
    o.latency = std::time::Duration::from_secs_f64(latency);
    let sim = match Simulator::start(o) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ps3sim: cannot listen: {e}");
            return 1;
        }
    };
    println!("listening {}", sim.address);
    let _ = std::io::stdout().flush();
    eprintln!(
        "serving {} as a SACD Ripper server on {} (Ctrl-C to stop)",
        image.display(),
        sim.address
    );
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

pub fn isrc_submit(a: &IsrcArgs) -> i32 {
    use dsdbox_sacd::isrc;
    use dsdbox_sacd::musicbrainz::{self as mb, Client, Credentials, Fetch, Live};
    let fail = |m: &str| {
        eprintln!("dsdbox isrc-submit: {}", for_terminal(m));
        1
    };
    let disc = match dsdbox_sacd::source::IsoSource(PathBuf::from(&a.image))
        .open(
            Want::Toc,
            &mut dsdbox_sacd::source::Ctx {
                cancel: &CancelToken::new(),
                events: &mut |_| {},
                workdir: &std::env::temp_dir(),
            },
        )
        .and_then(|o| dsdbox_sacd::source::open_disc(&o.image))
    {
        Ok(d) => d,
        Err(e) => return fail(&format!("{}: {e}", a.image)),
    };
    let toc = disc.toc();
    let view = mb::disc_view(toc);
    let Some(area) = view.stereo.clone() else {
        return fail("the disc has no stereo area");
    };
    let replay;
    let live;
    let fetch: &dyn Fetch = match &a.mb_replay {
        Some(dir) => match mb::Replay::from_dir(dir) {
            Ok(r) => {
                replay = r;
                &replay
            }
            Err(e) => return fail(&format!("--mb-replay {}: {e}", dir.display())),
        },
        None => {
            live = Live::new();
            &live
        }
    };
    let client = Client::new(fetch);
    let found = match client.find_release(&view, &area, a.mb_release.as_deref(), a.mb_text_search, 3.0) {
        Ok(Some(m)) => m,
        Ok(None) => return fail("no confident MusicBrainz match for this disc; give the release with --mb-release"),
        Err(e) => return fail(&format!("MusicBrainz lookup failed: {e}")),
    };
    let plan = match isrc::plan(&found, &area) {
        Ok(p) => p,
        Err(e) => return fail(&e.to_string()),
    };
    println!(
        "release https://musicbrainz.org/release/{} ({}, matched by {})",
        plan.release,
        for_terminal(found.release.title.as_deref().unwrap_or("?")),
        found.method
    );
    for s in &plan.submissions {
        println!("  track {:2}  {}  recording {}", s.track, s.isrc, s.recording);
    }
    for s in &plan.skipped {
        println!("  skipped: {}", for_terminal(s));
    }
    println!(
        "{} to submit, {} already on MusicBrainz, {} skipped",
        plan.submissions.len(),
        plan.already,
        plan.skipped.len()
    );
    if a.dry_run {
        println!("dry run: would POST to {}", client.submit_url());
        for b in isrc::bodies(&plan.submissions) {
            println!("{b}");
        }
        return 0;
    }
    if plan.submissions.is_empty() {
        return 0;
    }
    let Some(user) = a.user.clone().or_else(|| prompt::read_line("MusicBrainz user name: ", false)) else {
        return fail("no user name (use --user, or give it on standard input)");
    };
    let Some(password) = prompt::read_line("MusicBrainz password: ", true).filter(|p| !p.is_empty()) else {
        return fail("no password on standard input");
    };
    let auth = Credentials { user, password };
    match isrc::submit(&client, &plan, &auth) {
        Ok(n) => {
            println!("submitted {} ISRC(s) in {n} request(s)", plan.submissions.len());
            0
        }
        Err(e) => fail(&format!("submission failed: {e}")),
    }
}
