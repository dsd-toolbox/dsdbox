#!/bin/bash
# Install test of the RPMs, as root on a clean system (a container; it installs and removes packages):
#   packaging/rpm/test-rpm.sh DIR
# DIR holds dsdbox-cli and dsdbox (rpm/package.sh, or a build of rpm/dsdbox-src.spec). Installs dsdbox-cli alone, starts it,
# measures a file up to the written report; installs dsdbox, starts it on a virtual screen until its page is drawn; removes
# both. On the RHEL family dsdbox has no program of its own, so nothing is started there.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: test-rpm.sh DIR" >&2; exit 2; }
dir=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")/.." && pwd)
export LC_ALL=C.UTF-8
t=$(mktemp -d)
gui=
stop_gui() { [[ -z $gui ]] || { kill -- "-$gui" 2>/dev/null || :; wait "$gui" 2>/dev/null || :; gui=; }; }
trap 'stop_gui; rm -rf "$t"' EXIT
ok() { echo "ok: $1"; }
bad() { echo "NOT OK: $1"; [[ ! -f $t/out ]] || tail -n 40 "$t/out" | sed 's/^/    /'; exit 1; }
quiet() { "$@" > "$t/out" 2>&1; }
install() { quiet dnf -y --setopt=install_weak_deps=False install "$@"; }

shopt -s nullglob
cli=("$dir"/dsdbox-cli-[0-9]*.rpm) app=("$dir"/dsdbox-[0-9]*.rpm)
[[ ${#cli[@]} -eq 1 && ${#app[@]} -eq 1 ]] || { echo "NOT OK: $dir must hold one dsdbox-cli and one dsdbox package"; exit 1; }
# shellcheck source=/dev/null
. /etc/os-release
echo "on $PRETTY_NAME"
libraries() {  # PROGRAM: every library is there with what the package asked for, before the test installs anything
    quiet ldd "$1" || bad "ldd $1"
    ! grep -q 'not found' "$t/out" || bad "$1 lacks libraries"
}

install "${cli[0]}" || bad "installs dsdbox-cli"
libraries /usr/bin/dsdbox
quiet dsdbox --version || bad "dsdbox --version"
# The program names the version of Cargo.toml, which has no beta suffix: 0.1.0 in the packages of 0.1.0-beta.1.
version=$(cut -d - -f 1 "$here/VERSION")
[[ $(head -n 1 "$t/out") == "dsdbox $version"* ]] || bad "dsdbox --version is not $version"
ok "dsdbox-cli installs and starts: $(head -n 1 "$t/out")"
mkdir "$t/report" "$t/home"
quiet env HOME="$t/home" dsdbox measure -o "$t/report" "$here/../testdata/test-stereo-dsd64-1khz.dsf" || bad "measure"
reports=("$t"/report/*.analysis.json)
[[ ${#reports[@]} -eq 1 && -s ${reports[0]} ]] || bad "measure wrote no report"
ok "a measurement ends in a report"

install "${app[0]}" || bad "installs dsdbox"
quiet rpm -V dsdbox dsdbox-cli || bad "the installed files differ from the packages"
ok "dsdbox installs"
{ rpm -ql dsdbox; rpm -ql dsdbox-cli; } | sort -u | while IFS= read -r f; do [[ ! -f $f ]] || echo "$f"; done > "$t/files"
grep -qx /usr/bin/dsdbox "$t/files" || bad "the list of installed files"

if [[ " $ID ${ID_LIKE:-} " == *" rhel "* ]]; then
    [[ ! -e /usr/bin/dsdbox-gui ]] || bad "dsdbox has a desktop app here: test it"
else
    libraries /usr/bin/dsdbox-gui
    install xdg-utils perl-File-MimeInfo || bad "tools for the file types"
    quiet "$here/test-mime.sh" || bad "file types"
    cat "$t/out"
    install dbus-daemon xorg-x11-server-Xvfb xorg-x11-xauth xwininfo xwd || bad "tools for the virtual screen"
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
fi

quiet dnf -y remove dsdbox dsdbox-cli || bad "removes"
while IFS= read -r f; do [[ ! -e $f ]] || { rm -f "$t/out"; bad "left after the removal: $f"; }; done < "$t/files"
ok "both packages are removed, no file is left"
