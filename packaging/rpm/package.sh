#!/bin/sh
# Pack the staged binaries (packaging/stage) as the two RPMs, as root on Fedora: build.sh runs it in a container, the CI
# job in its own. Output: packaging/dist/rpm/.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
dnf -y install rpm-build desktop-file-utils libappstream-glib
ver=$(tr - "~" < "$here/VERSION")
top=$(mktemp -d)
trap 'rm -rf "$top"' EXIT
mkdir -p "$here/dist/rpm"
rpmbuild -bb "$here/rpm/dsdbox.spec" --define "_topdir $top" \
    --define "pkgversion $ver" --define "stagedir $here/stage" --define "datadir_src $here/data"
cp "$top"/RPMS/*/*.rpm "$here/dist/rpm/"
ls -l "$here/dist/rpm"
