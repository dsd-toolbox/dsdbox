#!/bin/sh
# Build DEBs with dpkg-deb in a Debian 13 container. Output: packaging/dist/deb/. Needs packaging/stage.
# Installs dsdbox (GUI) and dsdbox-cli (the dsdbox command) as two packages.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
ver=$(cat "$here/VERSION" | tr - "~")
mkdir -p "$here/dist/deb"
podman run --rm --cpus 3 --memory 6g -v "$here":/pkg:Z -w /pkg docker.io/library/debian:13 sh -ec "
apt-get update -qq && apt-get install -y -qq --no-install-recommends dpkg-dev desktop-file-utils appstream >/dev/null
arch=\$(dpkg --print-architecture)
b=/tmp/build
rm -rf \$b; mkdir -p \$b/tui/DEBIAN \$b/gui/DEBIAN
install -Dm755 stage/bin/dsdbox \$b/tui/usr/bin/dsdbox
mkdir -p \$b/tui/usr/share; cp -r stage/share/. \$b/tui/usr/share/
install -Dm755 stage/bin/dsdbox-gui \$b/gui/usr/bin/dsdbox-gui
install -Dm644 data/io.github.dsd_toolbox.dsdbox.desktop \$b/gui/usr/share/applications/io.github.dsd_toolbox.dsdbox.desktop
mkdir -p \$b/gui/usr/share/icons; cp -r data/icons/hicolor \$b/gui/usr/share/icons/
install -Dm644 data/io.github.dsd_toolbox.dsdbox.metainfo.xml \$b/gui/usr/share/metainfo/io.github.dsd_toolbox.dsdbox.metainfo.xml
desktop-file-validate \$b/gui/usr/share/applications/io.github.dsd_toolbox.dsdbox.desktop
mkdir -p \$b/tui/usr/share/doc/dsdbox-cli \$b/gui/usr/share/doc/dsdbox
printf 'Licence: GPL-3.0-or-later\nSee /usr/share/common-licenses/GPL-3\n' > \$b/tui/usr/share/doc/dsdbox-cli/copyright
# The texts are in the copyright file too: minimal systems leave out every other file of /usr/share/doc.
(echo; cat stage/third-party-notices.md) >> \$b/tui/usr/share/doc/dsdbox-cli/copyright
cp \$b/tui/usr/share/doc/dsdbox-cli/copyright \$b/gui/usr/share/doc/dsdbox/copyright
install -m644 stage/third-party-notices.md \$b/tui/usr/share/doc/dsdbox-cli/
install -m644 stage/third-party-notices.md \$b/gui/usr/share/doc/dsdbox/
cat > \$b/tui/DEBIAN/control <<C
Package: dsdbox-cli
Version: $ver-1
Architecture: \$arch
Maintainer: aclater <105859+aclater@users.noreply.github.com>
Section: sound
Priority: optional
Homepage: https://github.com/dsd-toolbox/dsdbox
Description: dsdbox command line and terminal app
 Measure, convert and upsample DSD audio, extract SACD and PS3 images.
C
cat > \$b/gui/DEBIAN/control <<C
Package: dsdbox
Version: $ver-1
Architecture: \$arch
Depends: dsdbox-cli (= $ver-1), libwebkit2gtk-4.1-0, libgtk-3-0
Maintainer: aclater <105859+aclater@users.noreply.github.com>
Section: sound
Priority: optional
Homepage: https://github.com/dsd-toolbox/dsdbox
Description: dsdbox, graphical application
 Measure, convert and upsample DSD audio, extract SACD and PS3 images.
C
dpkg-deb --root-owner-group -Zxz --build \$b/tui /pkg/dist/deb/dsdbox-cli_$ver-1_\$arch.deb
dpkg-deb --root-owner-group -Zxz --build \$b/gui /pkg/dist/deb/dsdbox_$ver-1_\$arch.deb
"
ls -l "$here/dist/deb"
