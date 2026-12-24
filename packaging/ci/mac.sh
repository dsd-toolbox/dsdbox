#!/bin/sh
# Build, test and package the macOS beta (unsigned) on a Mac or in a Mac VM. Run from the repository root with sh.
# Output: out/  (dmg, zip of the .app, SHA256SUMS). Installs rustup into the user's home when missing.
# Tool versions: packaging/ci/tools.env.
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=packaging/ci/tools.env
. packaging/ci/tools.env
ver=$(cat packaging/VERSION)
arch=$(uname -m)
case $arch in arm64) a=aarch64;; *) a=$arch;; esac
tag=dsdbox-$ver-$a-macos-unsigned

echo "== toolchain"
sw_vers
command -v cmake >/dev/null || { echo "cmake is missing (libflac-sys builds libFLAC with it)" >&2; exit 3; }
xcode-select -p || { echo "Xcode command line tools are missing; cannot be installed headless" >&2; exit 3; }
if ! command -v rustup >/dev/null; then
  case $a in aarch64) sum=$RUSTUP_SHA256_AARCH64;; x86_64) sum=$RUSTUP_SHA256_X86_64;; *) echo "no rustup for $a" >&2; exit 3;; esac
  init=$(mktemp -d)
  curl -fsSL -o "$init/rustup-init" "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/$a-apple-darwin/rustup-init"
  echo "$sum  $init/rustup-init" | shasum -a 256 -c -
  chmod +x "$init/rustup-init"
  "$init/rustup-init" -y --profile minimal --default-toolchain none
  rm -rf "$init"
fi
rustup toolchain install "$RUST_VERSION" --profile minimal --no-self-update
export RUSTUP_TOOLCHAIN="$RUST_VERSION"
rustc --version; cargo --version

echo "== build release binaries"
cargo build --release --locked -p dsdbox-gui -p dsdbox

echo "== smoke test"
tui=target/release/dsdbox
"$tui" --version
rm -rf dump && mkdir dump
"$tui" --dump dump testdata/test-stereo-dsd64-1khz.dsf
n=$(find dump -type f | wc -l)
[ "$n" -gt 0 ] || { echo "tui --dump wrote nothing" >&2; exit 1; }
echo "dump wrote $n files"

echo "== core tests (real conversions)"
cargo test -p dsdbox-core --release --locked --no-fail-fast

echo "== installer"
cargo install tauri-cli --version "=$TAURI_CLI_VERSION" --locked --root target/tools
tauri=$PWD/target/tools/bin/cargo-tauri
(cd apps/tauri/src-tauri && "$tauri" icon icons/icon.png && "$tauri" build --config ../../../packaging/tauri.bundle.conf.json --bundles app,dmg)

echo "== collect"
rm -rf out && mkdir out
cp target/release/bundle/dmg/*.dmg "out/$tag.dmg"
(cd target/release/bundle/macos && ditto -c -k --keepParent ./*.app "../../../../out/$tag-app.zip")
(cd out && shasum -a 256 ./* | sed 's# \./# #' > SHA256SUMS && ls -l && cat SHA256SUMS)
