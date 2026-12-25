#!/bin/bash
# The feature `listen` of dsdbox-core, which the other jobs leave out: lint and tests with the feature, on the Fedora CI
# image, which lacks the ALSA development package. No sound card is needed. On a machine that has the package
# (alsa-lib-devel, libasound2-dev) run `cargo test --locked -p dsdbox-core --features listen --test listen` instead.
set -euo pipefail
cd "$(dirname "$0")/.."

# No program may need an audio library until it turns the feature on. The second tree shows that the search finds cpal.
tree() { cargo tree --locked --workspace --target all --prefix none "$@"; }
off=$(tree)
on=$(tree --features dsdbox-core/listen)
if grep '^cpal ' <<< "$off"; then
  echo "cpal is in the default build"
  exit 1
fi
grep -m1 '^cpal ' <<< "$on"

work=$(mktemp -d)
trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
packages=(alsa-lib-devel)
. ci/unpack-rpms.sh
pkg-config --modversion alsa
export LIBRARY_PATH="$lib" LD_LIBRARY_PATH="$lib" CARGO_PROFILE_DEV_DEBUG=0

cargo clippy --locked -p dsdbox-core --features listen --all-targets -- -D warnings
cargo test --locked -p dsdbox-core --features listen --test listen
