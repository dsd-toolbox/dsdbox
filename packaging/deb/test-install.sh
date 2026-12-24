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
gui=
stop_gui() { [[ -z $gui ]] || { kill -- "-$gui" 2>/dev/null || :; wait "$gui" 2>/dev/null || :; gui=; }; }
trap 'stop_gui; rm -rf "$t"' EXIT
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

quiet apt-get install -y --no-install-recommends dbus xvfb xauth x11-utils x11-apps || bad "tools for the virtual screen"
mkdir "$t/home"
cat > "$t/window.sh" <<'W'
# Waits up to 40 s for the window, then for its page: an empty window has a handful of colours, the page has more.
# Only the end of the picture is read (960x600 points of 4 bytes): the file starts with a colour table.
dsdbox-gui & app=$!
for ((i = 0; i < 40; i++)); do
    sleep 1
    kill -0 "$app" 2>/dev/null || { echo "dsdbox-gui ended"; exit 1; }
    xwininfo -name dsdbox > /dev/null 2>&1 || continue
    colours=$(xwd -silent -name dsdbox 2>/dev/null | tail -c 2304000 | od -An -v -tx4 -w4 | sort -u | wc -l)
    echo "window after $((i + 1)) s, $colours colours"
    [[ $colours -lt 100 ]] || { kill "$app"; exit 0; }
done
exit 1
W
# Its own process group, so that nothing of it is left when the packages are removed.
set -m
env HOME="$t/home" XDG_RUNTIME_DIR="$t/home" timeout 90 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" \
    bash "$t/window.sh" > "$t/out" 2>&1 & gui=$!
set +m
wait "$gui" || bad "dsdbox-gui shows its page"
ok "dsdbox-gui starts and draws its page: $(grep '^window after' "$t/out" | tail -n 1)"
stop_gui

quiet apt-get remove -y dsdbox dsdbox-cli || bad "removes"
while IFS= read -r f; do [[ ! -e $f ]] || { rm -f "$t/out"; bad "left after the removal: $f"; }; done < "$t/files"
ok "both packages are removed, no file is left"
