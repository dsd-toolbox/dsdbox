#!/bin/bash
# The Rust tests of the desktop shell (apps/tauri/src-tauri) on the Fedora CI image, which lacks the webkit2gtk and
# gtk3 development packages; ci/unpack-rpms.sh gets them. On a machine that has the packages (see
# apps/tauri/NOTES.md) run `cargo test --locked -p dsdbox-gui` instead.
# With arguments it runs that command in place of the tests: ci/desktop-shell-tests.sh cargo build -p dsdbox-gui
set -euo pipefail
cd "$(dirname "$0")/.."

work=$(mktemp -d)
core=
trap '[ -z "$core" ] || kill "$core" 2>/dev/null || true; chmod -R u+w "$work"; rm -rf "$work"' EXIT

# The engine needs none of the packages: compile it while they download.
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked -p dsdbox-core > "$work/core.log" 2>&1 &
core=$!

packages=(webkit2gtk4.1-devel gtk3-devel libsoup3-devel javascriptcoregtk4.1-devel librsvg2-devel openssl-devel)
. ci/unpack-rpms.sh

pkg-config --modversion webkit2gtk-4.1 gtk+-3.0
echo "packages ready after ${SECONDS} s"
wait "$core" || {
  tail -n 40 "$work/core.log"
  exit 1
}
core=
echo "engine ready after ${SECONDS} s"

export LIBRARY_PATH="$lib" LD_LIBRARY_PATH="$lib"
if [ $# -gt 0 ]; then "$@"; else cargo test --locked -p dsdbox-gui; fi
