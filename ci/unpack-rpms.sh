# Sourced by scripts that need Fedora packages which the CI image lacks. The job's user is not root and cannot install
# them, so the packages named in the array `packages` are downloaded with what they need, their signatures checked, and
# unpacked in $work/root ($work: the caller's own temporary folder). Sets $lib and what pkg-config needs.
# shellcheck shell=bash disable=SC2154
mkdir "$work/rpms" "$work/root" "$work/home" "$work/keys"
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
