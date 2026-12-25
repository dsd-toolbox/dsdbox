#!/bin/sh
# Build the Flatpak bundle from packaging/stage with flatpak build-init (no flatpak-builder needed).
# The sandbox permissions are the finish-args of the manifest beside this file.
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
# Flatpak exports the type without its magic: outside the sandbox the ISO types of the desktop entry do the work.
install -Dm644 "$here/data/$app.xml" "$f/share/mime/packages/$app.xml"
install -Dm644 "$here/data/$app.metainfo.xml" "$f/share/metainfo/$app.metainfo.xml"
finish_args=$("$here/flatpak/finish-args.sh")
# shellcheck disable=SC2086 # one option per word
flatpak build-finish "$work/build" --command=dsdbox-gui $finish_args
flatpak build-export "$work/repo" "$work/build"
flatpak build-bundle "$work/repo" "$here/dist/$app-$ver.flatpak" "$app"
rm -rf "$work"
ls -l "$here/dist/$app-$ver.flatpak"
