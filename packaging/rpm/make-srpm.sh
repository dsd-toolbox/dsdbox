#!/bin/bash
# The source RPM of a release, for COPR:
#   packaging/rpm/make-srpm.sh REF OUTDIR
# From REF in this repository (the release's tag; any commit for a dry run): its source (git archive), its
# crates (cargo vendor of its Cargo.lock) and packaging/rpm/dsd-toolbox-src.spec with the version of
# packaging/VERSION filled in. Writes OUTDIR/dsd-toolbox-<version>-1.src.rpm (0.1.0~beta.1 for 0.1.0-beta.1).
# Needs git, cargo (with network, for vendoring), rpmbuild and xz. Fixed times and order.
set -euo pipefail

ref=$1 out=$2
here=$(cd "$(dirname "$0")" && pwd)
commit=$(git rev-parse --verify "$ref^{commit}")
version=$(git show "$commit:packaging/VERSION" | tr -d '[:space:]')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || { echo "make-srpm.sh: version '$version'" >&2; exit 1; }
rpmversion=${version/-/\~}
mtime=$(git log -1 --format=%ct "$commit")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/SOURCES" "$work/SPECS" "$out"

src=dsd-toolbox-$version
git archive --format=tar --prefix="$src/" "$commit" | gzip -n -9 > "$work/SOURCES/$src.tar.gz"
tar -C "$work" -xzf "$work/SOURCES/$src.tar.gz"
# crates-vendor, not vendor: the repository's vendor/ holds first-party snapshots (path dependencies).
(cd "$work/$src" && cargo vendor --locked --versioned-dirs crates-vendor > /dev/null)
tar -C "$work/$src" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime" \
    -cf - crates-vendor | xz -T0 -6 > "$work/SOURCES/$src-vendor.tar.xz"
date=$(LC_ALL=C date -u -d "@$mtime" '+%a %b %d %Y')
sed -e "s/@UPSTREAM@/$version/g" -e "s/@RPMVERSION@/$rpmversion/g" -e "s/@DATE@/$date/" \
    "$here/dsd-toolbox-src.spec" > "$work/SPECS/dsd-toolbox.spec"
if grep -n '@[A-Z]*@' "$work/SPECS/dsd-toolbox.spec"; then exit 1; fi

SOURCE_DATE_EPOCH=$mtime rpmbuild -bs --define "_topdir $work" --define "dist %{nil}" \
    --define "use_source_date_epoch_as_buildtime 1" "$work/SPECS/dsd-toolbox.spec"
cp "$work/SRPMS/dsd-toolbox-$rpmversion-1.src.rpm" "$out/"
ls -l "$out/dsd-toolbox-$rpmversion-1.src.rpm"
