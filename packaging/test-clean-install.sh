#!/bin/bash
# Test of the Linux archive and install.sh, as root on a clean Debian 13 or Ubuntu 24.04 (a container; it installs packages):
#   packaging/test-clean-install.sh DIR
# DIR holds the archive and SHA256SUMS of tarball.sh, with the real desktop app. Installs for all users as docs/install.md
# says, starts the command, measures a file up to the written report, adds the library package that docs/install.md names,
# starts the desktop app on a virtual screen until its page is drawn, uninstalls. The refusals are in test-install.sh.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: test-clean-install.sh DIR" >&2; exit 2; }
dir=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
ok() { echo "ok: $1"; }
bad() { echo "NOT OK: $1"; [[ ! -f $t/out ]] || tail -n 40 "$t/out" | sed 's/^/    /'; exit 1; }
quiet() { "$@" > "$t/out" 2>&1; }
installer() { DSDTB_BASE_URL="file://$dir" sh -s -- --system "$@" < "$here/install.sh" > "$t/out" 2>&1; }
files() { find /usr/local ! -type d | sort; }

# shellcheck source=/dev/null
. /etc/os-release
echo "on $PRETTY_NAME"
quiet apt-get update || bad "apt-get update"
quiet apt-get install -y --no-install-recommends curl || bad "installs curl"
[[ $(ldconfig -p) != *libwebkit2gtk* ]] || { rm -f "$t/out"; bad "not a clean system: WebKitGTK is here already"; }

files > "$t/before"
installer || bad "install.sh --system"
grep -q 'needs WebKitGTK 4.1' "$t/out" || bad "install.sh does not say that the desktop app lacks libraries"
ok "installs, and says which libraries the desktop app lacks"
[[ $(command -v dsdbox) == /usr/local/bin/dsdbox ]] || bad "dsdbox is not the installed one"
quiet dsdbox --version || bad "dsdbox --version"
grep -q '^dsdbox ' "$t/out" || bad "dsdbox --version"
ok "the command starts without them: $(cat "$t/out")"
mkdir "$t/report"
quiet dsdbox measure -o "$t/report" "$here/../testdata/test-stereo-dsd64-1khz.dsf" || bad "measure"
shopt -s nullglob
reports=("$t"/report/*.analysis.json)
[[ ${#reports[@]} -eq 1 && -s ${reports[0]} ]] || bad "measure wrote no report"
ok "a measurement ends in a report"

quiet apt-get install -y --no-install-recommends libwebkit2gtk-4.1-0 || bad "installs the library package"
quiet ldd /usr/local/bin/dsdbox-gui || bad "ldd dsdbox-gui"
! grep -q 'not found' "$t/out" || bad "dsdbox-gui lacks libraries with the package that docs/install.md names"
quiet apt-get install -y --no-install-recommends dbus xvfb xauth x11-utils x11-apps || bad "tools for the virtual screen"
quiet "$here/deb/test-window.sh" /usr/local/bin/dsdbox-gui || bad "dsdbox-gui shows its page"
ok "dsdbox-gui starts and draws its page: $(grep '^window after' "$t/out" | tail -n 1)"

installer --uninstall || bad "install.sh --system --uninstall"
diff "$t/before" <(files) > "$t/out" || bad "/usr/local differs from before the installation"
ok "uninstalled, no file is left"
