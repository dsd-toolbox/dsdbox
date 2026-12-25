# Dependency notes

Shared versions live in the root `[workspace.dependencies]` table; `cargo deny` runs with `multiple-versions = "deny"`
(each tolerated duplicate is listed in `deny.toml` with its reason).

## Building

- **libFLAC** (FLAC and Ogg FLAC output) is the one C dependency, through `libflac-sys` in `crates/core`. By default
  (feature `bundled-flac`) it compiles libFLAC and libogg from the crate's sources, which needs cmake and a C compiler.
  Distribution packages build with `--no-default-features` and link the system libFLAC (`-lFLAC`, package `flac-devel`
  or `libflac-dev`). The `unsafe` code for it is in `crates/core/src/engine/libflac.rs`. There is more only
  in `crates/core/src/mount.rs`, which asks a child process to stop, and in `crates/core/src/login.rs`, which writes a
  registry value; the rest of the crate denies it.
  Licences: `docs/third-party-notices.md`.
  - **Who watches it:** the maintainers of this repository. cargo-deny sees only advisories filed against the crate, not
    against the C code inside it. Before each release, compare the bundled versions (`docs/third-party-notices.md`) with
    the newest xiph/flac and xiph/ogg releases, and read the open advisories for `flac` and `libogg` (OSV, Debian tracker).
    If a fix that matters here is out and the crate has no release with it, build with `--no-default-features` against a
    fixed system library, or patch the crate through `[patch.crates-io]`.
  - **What reaches the library:** PCM from our own converter, and the title, artist, album and cover of the input file.
    dsdbox does not use its decoder, its cue sheet functions or the `flac` command.

## Tests only

- **playwright-core** (Apache-2.0) and **axe-core** (MPL-2.0) drive the browser suite in `apps/tauri/e2e`. They are pinned in
  its `package-lock.json`, have no dependencies of their own, and are not part of any build or package.

## Risks we accept

- **alac-encoder 0.3** (crates/core): a niche crate, about 42 k downloads, three dependants, last release in 2022, one
  owner. It is the only Rust ALAC encoder, and there is no popular crate that writes an MP4 container for it either (we
  write the container ourselves in `engine/m4a.rs`). It encodes 16-bit only. If it stops working with a future
  toolchain we vendor it; ALAC output can be dropped without touching the other formats.
- **chrono** (crates/sacd): flagged unmaintained (RUSTSEC-2026-0543); one local-date use. Moves to jiff or time when
  the sacd crate next changes.
- **audioproof, dsd-signal**: vendored snapshots until published, see `vendor/VENDORED.md`. Used without default features
  (no command line, no plots). audioproof brings md-5 0.10 (MIT or Apache-2.0, RustCrypto, on the digest 0.10 we already
  have) and makes tempfile a dependency of the app, not only of the tests.
- **fs4 1.1** (crates/core): free disk space of the output folder, which std does not offer, and the lock on the list of
  kept runs (std has file locks only since Rust 1.89). Vetted 23 Dec 2026: MIT OR
  Apache-2.0, 93 million downloads, 535 dependants, last release 2 Dec 2026, one owner. Only `available_space` and
  the file lock are used (feature `sync`); it adds no other new package (rustix and windows-sys are in the tree already). Not chosen:
  `fs2` (no release since 2018), `sysinfo` (seven times the size, processes and hardware we do not need).
- **cpal 0.18** (crates/core, feature `listen`, off by default): audio output for listening to a DSD track. No program we
  ship turns it on. On Linux it links the system's ALSA library (`alsa-lib-devel` or `libasound2-dev` to build); Windows
  and macOS need nothing more. Vetted 25 Dec 2026: Apache-2.0, 37 million downloads, 893 dependants, 6 releases in 12
  months, the last on 16 Aug 2026; 79 of the 122 issues opened in 12 months are closed, 89 are open, two of them marked
  "correctness" (cpal#1302, use of a Windows device list from another thread; cpal#1376, recording only). cpal#1390 can be
  heard with us: gaps on Linux when ALSA goes through PipeWire. Not chosen: `rodio` (resamples and mixes, and
  brings its own decoders; `deny.toml` denies it), one crate per system (`alsa`, `wasapi`, `coreaudio-rs`: three
  backends to write and test).

## Vetting of the direct dependencies

State of 23 Dec 2026. Versions are the ones in `Cargo.lock`; release counts include pre-releases. Figures come from
crates.io, the projects' GitHub issues and OSV. "Closed" counts the issues opened in the last 12 months that are
closed by now. "Oldest bug without a comment" is the oldest open bug report nobody has commented on. The sections
below the table say which open reports were read: all titles of the group, and the text of each report discussed
there. "Tree" is the number of crates the dependency brings, itself not counted, for all platforms and with build
tools; trees overlap. OSV lists no vulnerability for any locked version, only "unmaintained" notices for chrono and
for three crates of the zbus 5 family (`deny.toml` lists them).

### Main dependencies

| Crate | Licence | Downloads, dependants | Releases in 12 months, last stable | Closed | Open | Oldest bug without a comment | Tree |
|---|---|---|---|---|---|---|---|
| tauri 2.13.1 | Apache-2.0 or MIT | 58.0 M, 900 | 29, 12 Dec 2026 | 376 of 636 | 1301 | tauri#2586, Sep 2021 (macOS) | 385 |
| tauri plugins (five, below) | Apache-2.0 or MIT | 7.3 M to 31.4 M, 12 to 66 | 5 to 17 each, Oct to Nov 2026 | 78 of 154 (whole repository) | 367 (whole repository) | plugins-workspace#410, May 2023 (Android; oldest for these five) | 2 to 44 on top of tauri |
| ureq 3.6.0 | MIT or Apache-2.0 | 326 M, 6216 | 11, 5 Dec 2026 | 25 of 34 | 32 | ureq#1257, Dec 2026 | 51 |
| rustls 0.23.49 | Apache-2.0, ISC or MIT | 1.3 G, 7927 | 19, 11 Dec 2026 | 83 of 100 | 70 | no bug label; no open report of wrong data found | 34 |
| symphonia 0.6.1 | MPL-2.0 | 28.5 M, 577 | 4, 13 Aug 2026 | 59 of 108 | 74 | Symphonia#285, May 2024 | 28 |
| libflac-sys 0.3.4 | BSD-3-Clause | 132 k, 8 | 0, 4 Oct 2025 | none opened | 0 | none | 9 |
| libFLAC 1.5.0 (C, inside it) | BSD-3-Clause | not on crates.io | 0, 11 Feb 2025 | 11 of 42 | 75 | not searched | libogg 1.3.6 |
| alac-encoder 0.3.0 | Apache-2.0 or MIT | 42 k, 3 | 0, 10 Jan 2022 | none opened | 0 (2 pull requests) | none | 1 |
| scarletbook 1.3.4 | MIT or Apache-2.0 | 30 k, 2 | 19, 1.4.0 on 20 Dec 2026 | 162 of 165 | 3 | none | 12 |
| ratatui 0.30.2 | MIT | 86.8 M, 7664 | 4, 19 Jun 2026 | 75 of 98 | 127 | ratatui#966, Feb 2024 | 193 |

All of these except alac-encoder had commits in the second half of 2026.

**tauri** (desktop window; with tauri-build).
- Fit: the interface is HTML, so it needs a web view, and tauri uses the system's. It is the largest tree here.
- Open bugs read: the Linux ones of the last six months. One can be seen in our app: Ctrl+Z does not undo in text
  fields (tauri#16299). Another is blocked: a link dropped on the window could load that page in it (tauri#15721), so
  `main.rs` lets the window open only the app's own pages. Many of the others are about the CEF runtime, which we do not
  use.
- Alternatives: egui (38.5 M downloads, 11 releases in 12 months), slint (3.6 M, 10) and iced (4.0 M, none in
  12 months) draw their own widgets, so the interface would have to be rewritten.
- Verdict: keep.

**tauri plugins.** All come from the tauri project, in one repository.

| Plugin | Used for | Open | Open bugs that matter here |
|---|---|---|---|
| dialog 2.9.0 | file chooser, through the desktop portal | 31 | plugins-workspace#1635: crash when the window closes with a file dialog open (Linux) |
| opener 2.7.3 | "Open folder" | 14 | plugins-workspace#3750: the portal fallback on Linux cannot work; `main.rs` then opens the folder itself |
| notification 2.8.1 | "job finished" message | 32 | plugins-workspace#1089: not shown on Cinnamon |
| single-instance 2.5.5 | hands a file to the open window | 6 | plugins-workspace#3542: two windows are possible when starts race |
| window-state 2.5.1 | remembers the window size (on Linux only whether it is maximized) | 20 | plugins-workspace#3553: the window grows at each start on GNOME with Wayland; `window_size.rs` keeps the size on Linux instead |

- Opener, notification and single-instance use zbus 5, the source of the "unmaintained" notices. The move to zbus 6 is
  open upstream (plugins-workspace#3716); then those `deny.toml` entries go.
- Alternatives: `rfd`, `notify-rust` and direct D-Bus calls. The first two are what the plugins wrap, so they save little.
- Verdict: keep.

**ureq with rustls** (MusicBrainz lookup, cover art, ISRC submission).
- Fit: a blocking client is enough for a few requests. We allow https only, follow redirects ourselves with a host check,
  and cap time and body size. TLS is rustls with the aws-lc-rs provider, which contains C and assembly code.
- Open bugs read: ureq#1257 (an HTTP/1.0 connection is reused, so the next request fails), ureq#1175 (some certificate
  signature types are refused with rustls) and ureq#1249 (Windows, a function we do not call). They make a request
  fail; none returns wrong data. rustls has had seven security advisories, all fixed in the locked version.
- Alternatives: reqwest (1.08 G downloads) is built on an async runtime; attohttpc (43.4 M, MPL-2.0) and minreq (8.4 M) are
  smaller projects; native-tls (426 M) would tie TLS to each system's library.
- Verdict: keep, and take rustls updates promptly.

**symphonia** (reads AIFF, M4A, MP3, AAC and Ogg input of Upsample; decodes in the FLAC tests).
- Fit: one Rust decoder for all these formats, without C code. MPL-2.0 can be combined with our GPL.
- Open bugs read. **Wrong output:** an MP3 without a Xing or VBRI header loses audio at its end without an error
  (Symphonia#638; the code is in the locked version). 32-bit stereo FLAC can decode to wrong samples (Symphonia#585,
  Symphonia#692); Upsample reads `.flac` files another way. **Damaged or hostile files:** several reports of panics in the
  MP4 and Vorbis readers, which our job runner catches, and two that end the whole app (Symphonia#562, Symphonia#630).
- Activity: fixes are merged weekly, but none has been released since August, and the maintainer is looking for
  co-maintainers (Symphonia#203).
- Alternatives: ffmpeg-next (10.3 M downloads) needs the FFmpeg C libraries; separate crates per format (claxon, hound,
  minimp3) mean more code to follow and still lack AAC.
- Verdict: keep, with the MP3 loss and the two app-ending reports as open risks; update as soon as 0.6.2 is out.

**libflac-sys, with libFLAC and libogg** (writes FLAC and Ogg FLAC).
- Fit: the reference encoder. The crate is only bindings and a cmake build of the two C libraries; the C files are those of
  the upstream tags. Our `unsafe` calls are in one module.
- The crate: one owner, who published every release. All six issues ever opened are closed. Upstream releases arrived
  after about two months (libFLAC 1.5.0 of Feb 2025 in Apr 2025). There is no newer libFLAC or libogg than the bundled ones.
- Open libFLAC reports read: the titles of the newest 40 of 75. The memory errors among them are in the `flac` and `metaflac`
  commands, cue sheets, and a vendor string function (flac#855); the wrong seeks are in the decoder. We use none of these.
- Open advisories (Debian tracker, 23 Dec 2026): three for 1.5.0, without a fixed release. CVE-2026-137081 is a memory leak
  when one encoder is used for many streams; we delete the encoder after each file, which frees that memory.
  CVE-2026-132199 and CVE-2026-132857 have no public description yet; Debian rates them minor. Look at them again before a release.
- Alternatives: flac-codec 1.3.3 (Rust only), used before: it writes a broken stream when the last block is very short
  (flac-codec#14), and its files were up to 15 % larger. flacenc (1.2 M downloads, Rust only, no Ogg). flac-bound (84 k
  downloads, last release Nov 2024) is a wrapper around the same C library; we did not look at it further.
- Verdict: use it. Who watches the C code: see "Building" above.

**alac-encoder** (writes ALAC).
- Fit and risk: see "Risks we accept". It contains `unsafe` code; its input is samples we decoded, not bytes of a file.
- Open work read: two pull requests, from Jan 2022 and Oct 2026, both without a comment. The newer one adds a bit depth
  setting and fixes 20-bit and 24-bit reading, which we do not use.
- Alternatives: we found no other Rust encoder; FFmpeg and Apple's reference encoder are C code.
- Verdict: accepted risk; treat it as unmaintained.

**scarletbook** (reads SACD images).
- Our own project, so these figures are no independent judgement. It is young (first release 2 Nov 2026) and moves fast,
  so the version is pinned exactly; 1.4.0 is out and not taken yet.
- Open bugs read: one, in the C library's version text, which we do not use.
- Alternatives: we know of no other Rust crate; the C program `sacd_extract` would be an external tool.
- Verdict: keep.

**ratatui** (terminal app).
- Open bugs read: all 28 with the bug label. Most concern emoji and wide characters, or the inline mode. ratatui#1855
  (the layout can take very long) and ratatui#2742 (a blocked terminal stops drawing) could show in our app. None
  touches files.
- Alternatives: cursive (2.4 M downloads, last release Aug 2024); termion and crossterm alone have no widgets.
- Verdict: keep.

### Other direct dependencies

For these only licence, use, releases and OSV were checked, plus the open issue titles of claxon.

| Crate | Licence | Downloads | Last release | Used for |
|---|---|---|---|---|
| serde 1.0.230, serde_json 1.0.157 | MIT or Apache-2.0 | 2.0 G, 1.9 G | Dec 2026 | settings, web view messages, MusicBrainz answers |
| clap 4.6.10 | MIT or Apache-2.0 | 1.5 G | Nov 2026 | command line |
| clap_complete 4.6.12, clap_mangen 0.2.33 with roff 1.1.1 (build only) | MIT or Apache-2.0 | 163 M, 22.8 M, 24.1 M | Nov, Nov (0.3.4), Mar 2026 | shell completions and man pages, see below |
| http 1.6.0 | MIT or Apache-2.0 | 1.5 G | Dec 2026 | checking addresses before a request |
| dirs 7.0.0 | MIT or Apache-2.0 | 479 M | Sep 2026 | user folders |
| fs4 1.1.1 | MIT or Apache-2.0 | 93.5 M | Dec 2026 | free disk space before a conversion, lock on the list of runs |
| unicode-normalization 0.1.26, unicode-segmentation 1.14.0 | MIT or Apache-2.0 (the first also Unicode-3.0) | 791 M, 806 M | Oct and Dec 2026 | file names |
| unicode-general-category 1.1.0 | Apache-2.0 | 99.7 M | Sep 2025 | file names |
| md5 0.8.1 | Apache-2.0 or MIT | 220 M | Jul 2026 | MusicBrainz's digest login, which requires MD5 |
| chrono 0.4.46 | MIT or Apache-2.0 | 1.1 G | Dec 2026 | see "Risks we accept" |
| dsd2pcm 0.2.1, dsd-upsample 0.2.0 | MIT or Apache-2.0 | 39 k, 15 k | Nov and Dec 2026 | conversion; our own projects |
| tempfile 3.27.0 (tests, and through audioproof) | MIT or Apache-2.0 | 1.2 G | Mar 2026 | temporary folders |
| libfuzzer-sys 0.4 (fuzzing) | MIT or Apache-2.0, and NCSA | 94.1 M | Jun 2026 | fuzz target |
| claxon 0.4.3 (tests) | Apache-2.0 | 6.6 M | Aug 2020 | second FLAC decoder in tests |

claxon also reaches the app through dsd2pcm, for the FLAC input of Upsample. It has had no release since 2020, and a
report of reads from uninitialised memory is open since 2021 (claxon#26).

**clap_complete and clap_mangen** run in `build.rs` of `apps/tui` on every build, on our own command definition; nothing of
them is in the program. Both belong to the clap project (same owners); roff, which clap_mangen brings, belongs to rust-cli.
- Open reports read: the titles of the 29 open completion bugs of clap, and of the three open clap_mangen issues. They make a completion or a man page less good
  (the oldest, clap#1596 of Nov 2019: special characters in zsh completions), none touches the build or the program.
- The completion tracker has 75 open and 126 closed issues; roff has 2 open. OSV lists nothing for the three.
- Alternatives: writing completions and man pages by hand, which drift from the program; `help2man` needs the built program.
- clap_mangen 0.3 is out; 0.2 still works with our clap. Take 0.3 with the next dependency update.
