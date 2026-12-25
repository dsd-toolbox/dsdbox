#!/bin/sh
# Build the DEBs with dpkg-deb, as root on Debian or Ubuntu: build.sh runs it in a container, the CI job in its own.
# Makes dsdbox (GUI) and dsdbox-cli (the dsdbox command) as two packages. Needs packaging/stage. Output: packaging/dist/deb/.
set -eu
cd "$(dirname "$0")/.."
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends dpkg-dev desktop-file-utils libxml2-utils >/dev/null
ver=$(tr - "~" < VERSION)-1
arch=$(dpkg --print-architecture)
maintainer="aclater <105859+aclater@users.noreply.github.com>"
b=$(mktemp -d)
trap 'rm -rf "$b"' EXIT
chmod 755 "$b"
mkdir -p dist/deb "$b/tui/DEBIAN" "$b/gui/DEBIAN" "$b/debian"

install -Dm755 stage/bin/dsdbox "$b/tui/usr/bin/dsdbox"
cp -r stage/share "$b/tui/usr/share"
gzip -9n "$b"/tui/usr/share/man/man1/*.1
install -Dm755 stage/bin/dsdbox-gui "$b/gui/usr/bin/dsdbox-gui"
install -Dm644 data/io.github.dsd_toolbox.dsdbox.desktop "$b/gui/usr/share/applications/io.github.dsd_toolbox.dsdbox.desktop"
mkdir -p "$b/gui/usr/share/icons"
cp -r data/icons/hicolor "$b/gui/usr/share/icons/"
install -Dm644 data/io.github.dsd_toolbox.dsdbox.xml "$b/gui/usr/share/mime/packages/io.github.dsd_toolbox.dsdbox.xml"
install -Dm644 data/io.github.dsd_toolbox.dsdbox.metainfo.xml "$b/gui/usr/share/metainfo/io.github.dsd_toolbox.dsdbox.metainfo.xml"
desktop-file-validate "$b/gui/usr/share/applications/io.github.dsd_toolbox.dsdbox.desktop"
xmllint --noout "$b/gui/usr/share/mime/packages/io.github.dsd_toolbox.dsdbox.xml"
# The date of the newest release, not of the build: the same sources give the same changelog.
released=$(sed -n 's/.*<release version="[^"]*" date="\([0-9-]*\)".*/\1/p' data/io.github.dsd_toolbox.dsdbox.metainfo.xml | head -n 1)
[ -n "$released" ] || { echo "no release date in the metainfo file" >&2; exit 1; }
for p in tui/usr/share/doc/dsdbox-cli gui/usr/share/doc/dsdbox; do
    mkdir -p "$b/$p"
    printf 'Licence: GPL-3.0-or-later\nSee /usr/share/common-licenses/GPL-3\n' > "$b/$p/copyright"
    # The texts are in the copyright file too: minimal systems leave out every other file of /usr/share/doc.
    { echo; cat stage/third-party-notices.md; } >> "$b/$p/copyright"
    install -m644 stage/third-party-notices.md "$b/$p/"
    printf 'dsdbox (%s) unstable; urgency=medium\n\n  * Release %s, see https://github.com/dsd-toolbox/dsdbox/releases\n\n -- %s  %s\n' \
        "$ver" "$(cat VERSION)" "$maintainer" "$(LC_ALL=C date -u -R -d "$released")" | gzip -9n > "$b/$p/changelog.Debian.gz"
done

# The libraries the command needs, with the C library version it was built for: an older system must refuse the package.
# dpkg-shlibdeps wants a debian/control beside it.
printf 'Source: dsdbox\n\nPackage: dsdbox-cli\nArchitecture: any\n' > "$b/debian/control"
libs=$(cd "$b" && dpkg-shlibdeps -O tui/usr/bin/dsdbox)
libs=${libs#shlibs:Depends=}
case $libs in *"libc6 (>= "*) ;; *) echo "no libc6 version in the dependencies: $libs" >&2; exit 1 ;; esac
# The GUI's libraries are not installed here, which dpkg-shlibdeps needs; its C library version is in its symbols.
libc=$(objdump -T "$b/gui/usr/bin/dsdbox-gui" | sed -n 's/.*(\{0,1\}GLIBC_\(2\.[0-9.]*\).*/\1/p' | sort -Vu | tail -n 1)
[ -n "$libc" ] || { echo "no C library version in dsdbox-gui" >&2; exit 1; }

control() {  # DIR PACKAGE DEPENDS TITLE
    cat > "$b/$1/DEBIAN/control" <<C
Package: $2
Version: $ver
Architecture: $arch
Depends: $3
Maintainer: $maintainer
Section: sound
Priority: optional
Homepage: https://github.com/dsd-toolbox/dsdbox
Description: $4
 Measure, convert and upsample DSD audio, extract SACD and PS3 images.
C
    (cd "$b/$1" && find usr -type f -exec md5sum {} + | LC_ALL=C sort -k 2 > DEBIAN/md5sums)
    dpkg-deb --root-owner-group -Zxz --build "$b/$1" "dist/deb/$2_${ver}_$arch.deb"
}
control tui dsdbox-cli "$libs" "DSD audio toolbox, command line and terminal app"
control gui dsdbox "dsdbox-cli (= $ver), libc6 (>= $libc), libwebkit2gtk-4.1-0, libgtk-3-0" "DSD audio toolbox, graphical application"
ls -l dist/deb
