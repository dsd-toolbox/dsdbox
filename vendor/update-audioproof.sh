#!/bin/sh
# Refresh vendor/audioproof and vendor/dsd-signal from a checkout of https://github.com/dsd-toolbox/audioproof.
# Usage: vendor/update-audioproof.sh /path/to/audioproof [tag or commit, default HEAD]
# Takes committed files only (git archive), without tests, test vectors or examples.
# Then applies vendor/patches/*.patch, if there are any. When one no longer applies, the script stops: if the fix is in
# the new snapshot, delete the patch file and its line in VENDORED.md; if not, redo the patch.
# Last it formats the copy with this repository's rustfmt.toml, because `cargo fmt --all --check` in CI reads it too.
# The new copy is made beside the old one and takes its place only when every step worked.
set -eu
src=${1:?path to the audioproof repository}
here=$(cd "$(dirname "$0")" && pwd)
commit=$(git -C "$src" rev-parse --verify "${2:-HEAD}^{commit}")
new=$(mktemp -d "$here/.new.XXXXXX")
trap 'rm -rf "$new"' EXIT
trap 'exit 1' HUP INT TERM

# git archive's exit status would be lost in a pipe, so it writes a file.
take() { # take DIR STRIP PATH...
  dir=$1 strip=$2
  shift 2
  git -C "$src" archive -o "$new/part.tar" "$commit" "$@"
  tar -x -C "$dir" --strip-components="$strip" -f "$new/part.tar"
  rm "$new/part.tar"
}
mkdir "$new/audioproof" "$new/dsd-signal"
take "$new/audioproof" 2 crates/audioproof/Cargo.toml crates/audioproof/API.md crates/audioproof/data crates/audioproof/src
take "$new/dsd-signal" 2 crates/dsd-signal/Cargo.toml crates/dsd-signal/src

# The snapshots are not members of the source's workspace here: write its values into them.
git -C "$src" show "$commit:Cargo.toml" > "$new/workspace.toml"
for key in version edition license rust-version; do
  line=$(sed -n '/^\[workspace\.package\]/,/^\[/p' "$new/workspace.toml" | grep "^$key = ") || {
    echo "no $key in [workspace.package] of the source" >&2
    exit 1
  }
  sed -i "s|^$key\.workspace = true|$line|" "$new/audioproof/Cargo.toml" "$new/dsd-signal/Cargo.toml"
done
for d in audioproof dsd-signal; do
  take "$new/$d" 0 LICENSE-MIT LICENSE-APACHE NOTICE
  sed -i '/^\[dev-dependencies\]/,$d' "$new/$d/Cargo.toml"
done
for p in "$here"/patches/*.patch; do
  [ -e "$p" ] || continue
  patch -d "$new" -p2 --forward --fuzz=0 < "$p" || { echo "does not apply: $p" >&2; exit 1; }
done
find "$new" -name '*.rs' -exec rustfmt --edition 2021 --config-path "$here/.." {} +

rm -rf "$here/audioproof" "$here/dsd-signal"
mv "$new/audioproof" "$new/dsd-signal" "$here/"
sed -i "s/at commit [0-9a-f]*/at commit $commit/" "$here/VENDORED.md"
echo "vendored audioproof at $commit"
