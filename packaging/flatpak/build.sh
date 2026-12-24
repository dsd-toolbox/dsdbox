#!/bin/sh
# Build the Flatpak bundle from packaging/stage with flatpak build-init (no flatpak-builder needed).
# Needs org.gnome.Platform//51 installed. Output: packaging/dist/io.github.dsd_toolbox.dsdbox-<version>.flatpak
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
ver=$(cat "$here/VERSION")
app=io.github.dsd_toolbox.dsdbox
work=$here/flatpak/work
rm -rf "$work"
mkdir -p "$here/dist" "$work"
flatpak build-init "$work/build" "$app" org.gnome.Platform org.gnome.Platform 51
f=$work/build/files
install -Dm755 "$here/stage/bin/dsdbox-gui" "$f/bin/dsdbox-gui"
install -Dm755 "$here/stage/bin/dsdbox" "$f/bin/dsdbox"
mkdir -p "$f/share/icons"
cp -r "$here/stage/share/." "$f/share/"
install -Dm644 "$here/stage/third-party-notices.md" "$f/share/licenses/$app/third-party-notices.md"
cp -r "$here/data/icons/hicolor" "$f/share/icons/"
install -Dm644 "$here/data/$app.desktop" "$f/share/applications/$app.desktop"
install -Dm644 "$here/data/$app.metainfo.xml" "$f/share/metainfo/$app.metainfo.xml"
flatpak build-finish "$work/build" --command=dsdbox-gui \
    --socket=wayland --socket=fallback-x11 --share=ipc --device=dri \
    --filesystem=xdg-music \
    --talk-name=org.freedesktop.Notifications \
    --talk-name=org.freedesktop.portal.Desktop
flatpak build-export "$work/repo" "$work/build"
flatpak build-bundle "$work/repo" "$here/dist/$app-$ver.flatpak" "$app"
rm -rf "$work"
ls -l "$here/dist/$app-$ver.flatpak"
