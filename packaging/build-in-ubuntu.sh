#!/bin/sh
# Build both release binaries: the part of build-binaries.sh that runs inside the Ubuntu 24.04 container, as root.
# The CI job of the .deb files (.forgejo/workflows/deb.yml) runs it too. Output: $CARGO_TARGET_DIR/release, or target/release.
set -eu
cd "$(dirname "$0")/.."
export DEBIAN_FRONTEND=noninteractive PATH="$HOME/.cargo/bin:$PATH"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential cmake pkg-config curl ca-certificates \
  libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev librsvg2-dev libssl-dev >/dev/null
if ! command -v cargo >/dev/null; then
    # To a file first: a failed download must stop the build, and in a pipe it would not.
    rustup=$(mktemp)
    curl -fsSL --retry 3 https://sh.rustup.rs -o "$rustup"
    sh "$rustup" -y --profile minimal >/dev/null
    rm "$rustup"
fi
cargo build --release --locked -p dsdbox-gui -p dsdbox
