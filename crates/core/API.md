# dsdbox_core API

Shell-independent. No UI types; every type is `serde` (JSON). Work runs on worker threads.

## Core
- `let (core, rx) = Core::new();` `Core` is `Clone + Send + Sync`; `rx: Receiver<Event>`.
- `core.submit(JobSpec) -> JobId` queues a job (one runs at a time; `set_max_parallel(n)`).
- `core.cancel(id)`, `cancel_all()`: queued jobs end at once; a running job stops at its next progress call and deletes its partial output.
- `core.retry(id)` (failed/cancelled only), `core.remove(id)` (finished only), `core.jobs()`, `core.job(id)`, `core.results()`, `core.clear_results()`, `core.wait(id, timeout)` (tests).
- `core.probe_iso(path) -> Result<DiscInfo, String>`: areas, tracks, titles, seconds of an SACD ISO.
- `core.check_start(&[JobSpec]) -> StartCheck{need_bytes, free_bytes, seconds, enough, text}`: disk space (an upper bound) and time for conversions that are about to start; `text` says it in words. `seconds` is known once a conversion with the same rate, format and bits has finished in this session. A job with `Skip` whose output exists is left out, and `text` says how many there are. Other job kinds are not checked. Each conversion checks the disk again when its turn comes and fails with a sentence when it is too full.
- `core.ps3_status(host, port)`, `core.probe_ps3(host, port)`: whether the PS3 answers, and its disc (table of contents only). `host` is a plain name or IP address (`check_ps3_address`); a URL, a path or `host:port` is refused before any network use. The protocol has no authentication and no encryption; the app opens no listening port.
- `core.find_converters() -> ConverterSearch{converters, help, note}`: FFmpeg, SoX, SoX_ng and dsd2pcm on this computer, each with `installed`, `path`, `version`, `reads_dsf` (`yes|no|unknown`, from a run on a tiny generated DSF file) and `problem` in words. It looks in the usual install folders of macOS and Windows, then in `PATH`. `help` lists install commands for this system. It starts programs (time limits: 3 s for the version, 1 s for the DSF check): call it off the UI thread. `converters::search` takes another `Machine` for tests.
- `AddedConverters::new(settings::added_converters_path())`: programs the user adds. `list() -> AddedList{converters, kinds, note}` (each converter: `id`, `name`, `kind`, `state` `new|ready|changed|missing`, `size`, `sha256`; never a path), `add(kind, choose)` (`choose` is the shell's file window, called by the core; nothing is started), `allow(id, sha256)` (the hash the user was shown), `check(id, limit)` (converts a tiny DSF file), `remove(id)`. A `ToolKind` is a fixed argument list; there is no free-text command. Before a run the size and SHA-256 must be the allowed ones. It reads and starts whole programs: call it off the UI thread.
- `core.measure_status()`: reports "coming in a later beta" for now.
- `core.shutdown(timeout) -> bool`: cancels everything and waits until the engines have removed their partial output; call it when the app ends.
- `launch::file_arg(args, cwd)`: the file a start (or a second start) names. `support_log::SupportLog`: the log file for problem reports.
- `core.estimate(&[JobSpec]) -> Estimate`: output size, working time, free disk space, whether it fits and whether it is above 20 GB, for `Convert` and `Upsample` jobs to one folder, from the input headers (it reads files: call it off the UI thread). The time uses a first guess, then the speed of the last job. `Existing::Skip` counts existing files as nothing. The engines make the same check when a job starts and fail it when the file does not fit.
- `default_output_dir()`: `~/Music/dsdbox`.

## Job specs (`JobSpec`, tagged by `kind`)
- `Convert(ConvertSpec{input, out_dir, rate_hz, format, bits, low_pass, gain_db})`: DSF/DFF (DSD64) to PCM, rate 88200/176400/352800 (dsd2pcm 0.2.1). `format` `wav|flac|ogg_flac|aiff|alac` (default wav; ALAC `.m4a` is 16-bit only, title/artist/album are carried over from a DSF's ID3 tag), `bits` 16|24 (default 24; 16-bit is TPDF-dithered with a fixed seed). FLAC and Ogg FLAC (`.oga`, format `ogg_flac`) are written with libFLAC at level 8 (streaming; title/artist/album as Vorbis comments and the cover as a PICTURE block, from a DSF's ID3 tag). Output `<out_dir>/<stem>-<rate>[-16bit].<ext>`. `gain_db` 0 (default), 3 or 6; `low_pass` as for `Upsample` (`wide` not at 88.2 kHz). The result's `data` has `clipped`.
- `Upsample(UpsampleSpec{input, out_dir, mult, container, low_pass, gain_db, order})`: DSF/DFF/WAV/FLAC in, `mult` 64 (PCM input only), 128, 256, 512, 1024; container Dsf or Dff. Output `<stem>-DSD<mult>.<ext>`. `gain_db` -6 (default), -3 or 0; `order` 5 to 8 (default 6; not 8 at DSD128); `low_pass` `auto|low|standard|wide` acts on DSD64 input. A DSF tag is carried over to DSF whole, the common text tags of a PCM input too (no cover); DFF output has no tags. The result's `data` has `limited` and `clipped` (samples, all channels) beside the summary.
- `DiscIso(IsoSpec{iso, out_dir, area, tracks, container})`: `area` `stereo|multichannel|both` (`both`: every area the disc has, each in its own album folder); extract tracks (empty = all) to `<out_dir>/<album>/NN Title.dsf|dff` (scarletbook 1.3.4).
- `DiscPs3(Ps3Spec{host, port, out_dir, area, tracks, container})`: the same from a disc in a PS3 running SACD Ripper (port 2002 by default). A cancelled copy leaves no partial file.
- `Measure(MeasureSpec)`: accepted, then fails with "... coming in a later beta".

## Progress and results
`Event` (tagged `type`/`data`): `Job(Job)` on every change (state `queued|running|done|failed|cancelled`, `pct` 0..100, `message`, `elapsed_ms`; about 10 per second at most), `Result(JobResult)` when finished (input, output, outputs, out_dir, duration_ms, outcome `done|failed(msg)|cancelled`, detail), `Removed(id)`.
Engines never write the final file name until complete (temporary file, then rename).

## Seams
`Ps3Backend` trait (`status`, `copy`) is where the Rust PS3 client plugs in: `Core::with_ps3_backend(Arc<dyn Ps3Backend>)`. Default `SacdPs3`.
