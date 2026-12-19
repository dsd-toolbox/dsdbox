# Dependency notes

Shared versions live in the root `[workspace.dependencies]` table; `cargo deny` runs with `multiple-versions = "deny"`
(each tolerated duplicate is listed in `deny.toml` with its reason).

## Building

- **libFLAC** (FLAC and Ogg FLAC output) is the one C dependency, through `libflac-sys` in `crates/core`. By default
  (feature `bundled-flac`) it compiles libFLAC and libogg from the crate's sources, which needs cmake and a C compiler.
  Distribution packages build with `--no-default-features` and link the system libFLAC (`-lFLAC`, package `flac-devel`
  or `libflac-dev`). All `unsafe` code is in `crates/core/src/engine/libflac.rs`; the rest of the crate denies it.
  Licences: `docs/third-party-notices.md`.

## Risks we accept

- **alac-encoder 0.3** (crates/core): a niche crate, about 18 k downloads, three dependants, last release in 2022, one
  owner. It is the only Rust ALAC encoder, and there is no popular crate that writes an MP4 container for it either (we
  write the container ourselves in `engine/m4a.rs`). It encodes 16-bit only. If it stops working with a future
  toolchain we vendor it; ALAC output can be dropped without touching the other formats.
- **chrono** (crates/sacd): flagged unmaintained (RUSTSEC-2026-0543); one local-date use. Moves to jiff or time when
  the sacd crate next changes.
- **dsd-measure, dsd-signal**: vendored snapshots until published, see `vendor/VENDORED.md`.
