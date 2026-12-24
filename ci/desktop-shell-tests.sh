#!/bin/bash
# The Rust tests of the desktop shell (apps/tauri/src-tauri) on the Fedora CI image, which lacks the webkit2gtk and
# gtk3 development packages. The job's user is not root and cannot install them, so they are downloaded, their
# signatures checked, and unpacked in a temporary folder. On a machine that has the packages (see
# apps/tauri/NOTES.md) run `cargo test --locked -p dsdbox-gui` instead.
# With arguments it runs that command in place of the tests: ci/desktop-shell-tests.sh cargo build -p dsdbox-gui
set -euo pipefail
cd "$(dirname "$0")/.."

work=$(mktemp -d)
core=
trap '[ -z "$core" ] || kill "$core" 2>/dev/null || true; chmod -R u+w "$work"; rm -rf "$work"' EXIT
mkdir "$work/rpms" "$work/root" "$work/home" "$work/keys"

# The engine needs none of the packages: compile it while they download.
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked -p dsdbox-core > "$work/core.log" 2>&1 &
core=$!

packages=(webkit2gtk4.1-devel gtk3-devel libsoup3-devel javascriptcoregtk4.1-devel librsvg2-devel openssl-devel)
HOME="$work/home" dnf -y -q --setopt=install_weak_deps=False --setopt=retries=5 \
  download --resolve --destdir="$work/rpms" "${packages[@]}"

# `dnf download` does not check signatures: accept only packages signed with the image's own Fedora keys.
for key in /etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-*; do
  rpmkeys --dbpath "$work/keys" --import "$key" 2>/dev/null || true
done
rpmkeys --dbpath "$work/keys" --define '_pkgverify_level all' --checksig "$work"/rpms/*.rpm > "$work/checksig" || {
  grep -v 'digests signatures OK$' "$work/checksig"
  exit 1
}

rm -f "$work"/rpms/glibc-*.rpm # keep the image's own C library
# One tar for all (-i: go on after each archive's end), so that read-only folders are set only at the very end.
for rpm in "$work"/rpms/*.rpm; do
  rpm2archive -n - < "$rpm"
done | tar -xi --no-same-owner --delay-directory-restore -C "$work/root"
chmod -R u+w "$work/root"

# A library that the image already has is not downloaded: point its development link at the image's copy.
lib="$work/root/usr/lib64"
while IFS= read -r link; do
  for target in /usr/lib64/"$(basename "$link")".*; do
    if [ -e "$target" ]; then ln -sfn "$target" "$link"; break; fi
  done
  [ -e "$link" ] || echo "note: no library for $(basename "$link")"
done < <(find "$lib" -maxdepth 1 -xtype l -name '*.so')

export PKG_CONFIG_PATH="$lib/pkgconfig:$work/root/usr/share/pkgconfig" PKG_CONFIG_SYSROOT_DIR="$work/root"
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
