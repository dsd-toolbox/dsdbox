#!/bin/bash
# Install test of the .deb files, as root on a clean Debian 13 or Ubuntu 24.04 (a container; it installs and removes packages):
#   packaging/deb/test-install.sh DIR
# DIR holds the two files of make-debs.sh. Installs dsdbox-cli alone, starts it, measures a file up to the written
# report; installs dsdbox, starts it on a virtual screen until its page is drawn; removes both.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: test-install.sh DIR" >&2; exit 2; }
dir=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
ok() { echo "ok: $1"; }
bad() { echo "NOT OK: $1"; [[ ! -f $t/out ]] || tail -n 40 "$t/out" | sed 's/^/    /'; exit 1; }
quiet() { "$@" > "$t/out" 2>&1; }

shopt -s nullglob
cli=("$dir"/dsdbox-cli_*.deb) app=("$dir"/dsdbox_*.deb)
[[ ${#cli[@]} -eq 1 && ${#app[@]} -eq 1 ]] || { echo "NOT OK: $dir must hold one dsdbox-cli and one dsdbox package"; exit 1; }
# shellcheck source=/dev/null
. /etc/os-release
echo "on $PRETTY_NAME"
quiet apt-get update || bad "apt-get update"
libraries() {  # PROGRAM: every library is there with what the package asked for, before the test installs anything
    quiet ldd "$1" || bad "ldd $1"
    ! grep -q 'not found' "$t/out" || bad "$1 lacks libraries"
}

quiet apt-get install -y --no-install-recommends "${cli[0]}" || bad "installs dsdbox-cli"
libraries /usr/bin/dsdbox
quiet dsdbox --version || bad "dsdbox --version"
grep -q '^dsdbox ' "$t/out" || bad "dsdbox --version"
ok "dsdbox-cli installs and starts: $(cat "$t/out")"
mkdir "$t/report"
quiet dsdbox measure -o "$t/report" "$here/../../testdata/test-stereo-dsd64-1khz.dsf" || bad "measure"
reports=("$t"/report/*.analysis.json)
[[ ${#reports[@]} -eq 1 && -s ${reports[0]} ]] || bad "measure wrote no report"
ok "a measurement ends in a report"

quiet apt-get install -y --no-install-recommends "${app[0]}" || bad "installs dsdbox"
libraries /usr/bin/dsdbox-gui
ok "dsdbox installs"
notices=$here/../../docs/third-party-notices.md
for p in dsdbox-cli dsdbox; do
    quiet cmp "$notices" <(tail -c "$(stat -c %s "$notices")" "/usr/share/doc/$p/copyright") || bad "the licence texts in the copyright file of $p"
done
ok "both packages carry the licence texts of libFLAC and libogg"
dpkg -L dsdbox dsdbox-cli | sort -u | while IFS= read -r f; do [[ -d $f ]] || echo "$f"; done > "$t/files"
grep -qx /usr/bin/dsdbox-gui "$t/files" || bad "the list of installed files"

quiet apt-get install -y --no-install-recommends xdg-utils libfile-mimeinfo-perl || bad "tools for the file types"
quiet "$here/../test-mime.sh" || bad "file types"
cat "$t/out"

quiet apt-get install -y --no-install-recommends dbus xvfb xauth x11-utils x11-apps || bad "tools for the virtual screen"
quiet "$here/test-window.sh" dsdbox-gui || bad "dsdbox-gui shows its page"
ok "dsdbox-gui starts and draws its page: $(grep '^window after' "$t/out" | tail -n 1)"

quiet apt-get remove -y dsdbox dsdbox-cli || bad "removes"
while IFS= read -r f; do [[ ! -e $f ]] || { rm -f "$t/out"; bad "left after the removal: $f"; }; done < "$t/files"
ok "both packages are removed, no file is left"
