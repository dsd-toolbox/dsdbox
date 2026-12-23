# Dependency notes

Shared versions live in the root `[workspace.dependencies]` table; `cargo deny` runs with `multiple-versions = "deny"`
(each tolerated duplicate is listed in `deny.toml` with its reason).

## Risks we accept

- **alac-encoder 0.3** (crates/core): a niche crate, about 18 k downloads, three dependants, last release in 2022, one
  owner. It is the only Rust ALAC encoder, and there is no popular crate that writes an MP4 container for it either (we
  write the container ourselves in `engine/m4a.rs`). It encodes 16-bit only. If it stops working with a future
  toolchain we vendor it; ALAC output can be dropped without touching the other formats.
- **chrono** (crates/sacd): flagged unmaintained (RUSTSEC-2026-0543); one local-date use. Moves to jiff or time when
  the sacd crate next changes.
- **dsd-measure, dsd-signal**: vendored snapshots until published, see `vendor/VENDORED.md`.
- **fs4 1.1** (crates/core): free disk space of the output folder, which std does not offer. Vetted 23 Dec 2026: MIT OR
  Apache-2.0, 93 million downloads, 535 dependants, last release 2 Dec 2026, one owner. Only `available_space` is used,
  without default features; it adds no other new package (rustix and windows-sys are in the tree already). Not chosen:
  `fs2` (no release since 2018), `sysinfo` (seven times the size, processes and hardware we do not need).
