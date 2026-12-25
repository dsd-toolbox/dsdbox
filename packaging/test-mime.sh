#!/bin/bash
# Test of the file types of the installed dsdbox package; deb/test-install.sh and rpm/test-rpm.sh call it. Needs xdg-mime and
# the `mimetype` program it uses where no desktop runs. The desktop entry must name the types of disc images, DSF and DFF, and
# DSF and DFF files must get those types. An SACD image must get its own type by its content, and any other ISO must keep the
# type it has without dsdbox.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
unset XDG_CURRENT_DESKTOP DESKTOP_SESSION
bad() { echo "NOT OK: $1"; exit 1; }
command -v mimetype > /dev/null || bad "mimetype is not installed"

types=$(sed -n 's/^MimeType=/;/p' /usr/share/applications/io.github.dsd_toolbox.dsdbox.desktop)
for type in application/{x-sacd-image,x-cd-image,vnd.efi.iso,x-iso9660-image} audio/x-{dsf,dff}; do
    [[ $types == *";$type;"* ]] || bad "the desktop entry does not name $type"
done

cp "$here/../testdata/test-stereo-dsd64-1khz.dsf" "$t/a.dsf"
printf 'FRM8\0\0\0\0\0\0\0\4DSD ' > "$t/a.dff"
for ext in dsf dff; do
    type=$(xdg-mime query filetype "$t/a.$ext")
    [[ $type == "audio/x-$ext" ]] || bad "a .$ext file is $type"
done
cp "$here/../testdata/full-text.iso" "$t/sacd.iso"
type=$(xdg-mime query filetype "$t/sacd.iso")
[[ $type == application/x-sacd-image ]] || bad "an SACD image is $type"
truncate -s 2M "$t/data.iso"
printf CD001 | dd of="$t/data.iso" bs=1 seek=32769 conv=notrunc status=none
type=$(xdg-mime query filetype "$t/data.iso")
[[ $type == application/vnd.efi.iso || $type == application/x-cd-image ]] || bad "a data ISO is $type"
echo "ok: an SACD image has its own file type, a data ISO is still $type"
