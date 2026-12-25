#!/bin/bash
# Builds io.github.dsd_toolbox.dsdbox.flatpak from the release binary (workspace target dir), using the
# already installed org.gnome.Platform//51 as runtime. No flatpak-builder. Run from anywhere.
set -e
cd "$(dirname "$0")"
APP=io.github.dsd_toolbox.dsdbox
BIN=../../../target/release/dsdbox-gui
OUT=../../../out/flatpak
rm -rf "$OUT/build" "$OUT/repo"; mkdir -p "$OUT"
flatpak build-init "$OUT/build" $APP org.gnome.Platform org.gnome.Platform 51
install -Dm755 $BIN "$OUT/build/files/bin/dsdbox-gui"
mkdir -p "$OUT/build/files/share/icons"
cp -r ../../../packaging/data/icons/hicolor "$OUT/build/files/share/icons/"
install -Dm644 ../../../packaging/data/$APP.desktop "$OUT/build/files/share/applications/$APP.desktop"
# Right-click support: the SACD image type (flatpak exports mime packages named after the app id) and a KDE
# service menu entry (Dolphin reads it when the file is also copied to ~/.local/share/kio/servicemenus).
install -Dm644 ../../../packaging/data/$APP.xml "$OUT/build/files/share/mime/packages/$APP.xml"
install -Dm644 $APP.servicemenu.desktop "$OUT/build/files/share/kio/servicemenus/$APP.desktop"
# Files are chosen through the portal file chooser; the default output folder is ~/Music/dsdbox
# (xdg-music), which the app needs to write to.
# The permissions are those of the release Flatpak.
finish_args=$(../../../packaging/flatpak/finish-args.sh)
# shellcheck disable=SC2086 # one option per word
flatpak build-finish "$OUT/build" --command=dsdbox-gui $finish_args
flatpak build-export "$OUT/repo" "$OUT/build"
flatpak build-bundle "$OUT/repo" "$OUT/$APP.flatpak" $APP
ls -l "$OUT/$APP.flatpak"
