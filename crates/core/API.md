# dsdbox_core API

Shell-independent. No UI types; every type is `serde` (JSON). Work runs on worker threads.

## Core
- `let (core, rx) = Core::new();` `Core` is `Clone + Send + Sync`; `rx: Receiver<Event>`.
- `core.submit(JobSpec) -> JobId` queues a job (one runs at a time; `set_max_parallel(n)`).
- `core.cancel(id)`, `cancel_all()`: queued jobs end at once; a running job stops at its next progress call and deletes its partial output.
- `core.retry(id)` (failed/cancelled only), `core.remove(id)` (finished only), `core.jobs()`, `core.job(id)`, `core.results()`, `core.clear_results()`, `core.wait(id, timeout)` (tests).
- `core.probe_iso(path) -> Result<DiscInfo, String>`: areas, tracks, titles, seconds of an SACD ISO.
- `core.check_start(&[JobSpec]) -> StartCheck{need_bytes, free_bytes, seconds, enough, text}`: disk space (an upper bound) and time for conversions that are about to start; `text` says it in words. `seconds` is known once a conversion with the same rate, format and bits has finished in this session. Other job kinds are not checked. Each conversion checks the disk again when its turn comes and fails with a sentence when it is too full.
- `core.ps3_status(host, port)`, `core.probe_ps3(host, port)`: whether the PS3 answers, and its disc (table of contents only). `host` is a plain name or IP address (`check_ps3_address`); a URL, a path or `host:port` is refused before any network use. The protocol has no authentication and no encryption; the app opens no listening port.
- `core.ps3_tool() -> ToolStatus`: whether the PS3 backend can run, with its version; no network use.
- `core.lookup_iso(path)`, `core.lookup_ps3(host, port)`: start the MusicBrainz lookup of a loaded disc on a background thread; `Event::Lookup` tells how it goes and the copy of that disc uses the result. A second call for the same disc changes nothing. `core.lookup_cancel(key)` ignores it (`key` from `LookupInfo`).
- `core.check_existing(&[JobSpec]) -> Result<ExistingCheck{total, existing, folder}, String>`: how many of the files the jobs would write are there already. It waits for a running lookup, since that decides the names, and reads the disc: call it off the UI thread.
- `core.measure_status()`: for measuring a converter; reports "coming in a later beta" for now.
- `core.shutdown(timeout) -> bool`: cancels everything and waits until the engines have removed their partial output; call it when the app ends.
- `launch::file_arg(args, cwd)`: the file a start (or a second start) names. `support_log::SupportLog`: the log file for problem reports.
- `core.estimate(&[JobSpec]) -> Estimate`: output size, working time, free disk space, whether it fits and whether it is above 20 GB, for `Convert` and `Upsample` jobs to one folder, from the input headers (it reads files: call it off the UI thread). The time uses a first guess, then the speed of the last job. `Existing::Skip` counts existing files as nothing. The engines make the same check when a job starts and fail it when the file does not fit.
- `default_output_dir()`: `~/Music/dsdbox`, or an existing `~/Music/DSD Toolbox` while the first does not exist.
- `settings`: `settings_path()` (`~/.config/dsdbox/settings.toml` on Linux), `read_settings(path)`, `reset_settings(path)`.

## Job specs (`JobSpec`, tagged by `kind`)
All but `Measure` and `Analyse` also take `existing` `skip|replace|keep_both` (default skip; `keep_both` writes `name (2)`). The two disc jobs take `lookup` (default true: MusicBrainz names and front cover, needs the network).
- `Convert(ConvertSpec{input, out_dir, rate_hz, format, bits, low_pass, gain_db})`: DSF/DFF (DSD64) to PCM, rate 88200/176400/352800 (dsd2pcm 0.2.1). `format` `wav|flac|ogg_flac|aiff|alac` (default wav; ALAC `.m4a` is 16-bit only, title/artist/album are carried over from a DSF's ID3 tag), `bits` 16|24 (default 24; 16-bit is TPDF-dithered with a fixed seed). FLAC and Ogg FLAC (`.oga`, format `ogg_flac`) are written with libFLAC at level 8 (streaming; title/artist/album as Vorbis comments and the cover as a PICTURE block, from a DSF's ID3 tag). Output `<out_dir>/<stem>-<rate>[-16bit].<ext>`. `gain_db` 0 (default), 3 or 6; `low_pass` as for `Upsample` (`wide` not at 88.2 kHz). The result's `data` has `clipped`.
- `Upsample(UpsampleSpec{input, out_dir, mult, container, low_pass, gain_db, order})`: DSF/DFF/WAV/FLAC in; AIFF, M4A/MP4, MP3, AAC and Ogg are decoded to a temporary WAV first. `mult` 64 (PCM input only), 128, 256, 512, 1024; container Dsf or Dff. Output `<stem>-DSD<mult>.<ext>`. `gain_db` -6 (default), -3 or 0; `order` 5 to 8 (default 6; not 8 at DSD128); `low_pass` `auto|low|standard|wide` acts on DSD64 input. A DSF tag is carried over to DSF whole, the common text tags of a PCM input too (no cover); DFF output has no tags. The result's `data` has `limited` and `clipped` (samples, all channels) beside the summary.
- `DiscIso(IsoSpec{iso, out_dir, area, tracks, container})`: `area` `stereo|multichannel|both` (`both`: every area the disc has, each in its own album folder); extract tracks (empty = all) to `<out_dir>/<album>/NN Title.dsf|dff` (scarletbook 1.3.4).
- `DiscPs3(Ps3Spec{host, port, out_dir, area, tracks, container})`: the same from a disc in a PS3 running SACD Ripper (port 2002 by default). A cancelled copy leaves no partial file.
- `Analyse(AnalyseSpec{input, out_dir, spectrum})`: quick check of one file (`dsd-measure`). DSF/DFF: levels, dynamic range, bands and, with `spectrum`, the spectrum; WAV, FLAC, Ogg FLAC, AIFF and ALAC: levels and dynamic range. Writes `<out_dir>/<name>.analysis.json`; the same object is the result's `data`.
- `Measure(MeasureSpec{converter, profile, out_dir})`: measuring a converter; accepted, then fails with "... coming in a later beta".

## Progress and results
`Event` (tagged `type`/`data`): `Job(Job)` on every change (state `queued|running|done|failed|cancelled`, `pct` 0..100, `message`, `elapsed_ms`; about 10 per second at most), `Result(JobResult)` when finished (input, output, outputs, out_dir, duration_ms, outcome `done|failed(msg)|cancelled`, detail, data), `Removed(id)`, `Lookup(LookupInfo)` (key, status `running|matched|no_match|failed`, title, artist, year, cover as a `data:` URL). For the convert, upsample and disc jobs `data` holds the `Summary` (written, skipped, replaced, failed, folder).
Engines never write the final file name until complete (temporary file, then rename).

## Seams
`Ps3Backend` trait (`status`, `probe`, `copy`) is where another PS3 client plugs in: `Core::with_ps3_backend(Arc<dyn Ps3Backend>)`. Default `SacdPs3`.
