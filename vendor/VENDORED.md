# Vendored crates

- audioproof (called dsd-measure until 24 Dec 2026) and dsd-signal: snapshot of https://github.com/dsd-toolbox/audioproof
  at commit 9a7e011334e3efca22c4ad223bcd0552970d01ff
  (committed state only; tests, test vectors and examples left out; formatted with this repository's rustfmt.toml).
  Temporary until audioproof is published; refresh with vendor/update-audioproof.sh.

There are no local patches. A patch file in vendor/patches/ would be applied by the refresh script; name it here.
crates/core/tests/dff_chunks.rs checks that the DFF reader ends on chunk sizes that lie.
