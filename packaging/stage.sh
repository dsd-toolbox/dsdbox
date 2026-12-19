#!/bin/sh
# Copy the two release binaries into packaging/stage/bin, and the man pages and shell completions that the dsdbox
# build wrote (DIR/dsdbox-extras/share) into packaging/stage/share. Usage: stage.sh DIR  (DIR holds dsdbox-gui and dsdbox)
set -eu
[ $# -eq 1 ] || { echo "usage: stage.sh DIR" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
rm -rf "$here/stage"
mkdir -p "$here/stage/bin"
for b in dsdbox-gui dsdbox; do
    install -m755 "$1/$b" "$here/stage/bin/$b"
done
cp -r "$1/dsdbox-extras/share" "$here/stage/share"
ls -l "$here/stage/bin"
