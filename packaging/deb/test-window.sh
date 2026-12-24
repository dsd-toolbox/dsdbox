#!/bin/bash
# Starts a desktop program on a virtual screen, waits until its page is drawn, and stops it: packaging/deb/test-window.sh PROGRAM
# Used by the install tests (deb/test-install.sh, test-clean-install.sh). Needs dbus xvfb xauth x11-utils x11-apps.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: test-window.sh PROGRAM" >&2; exit 2; }
t=$(mktemp -d)
gui=
stop_gui() { [[ -z $gui ]] || { kill -- "-$gui" 2>/dev/null || :; wait "$gui" 2>/dev/null || :; gui=; }; }
trap 'stop_gui; rm -rf "$t"' EXIT
mkdir "$t/home"
cat > "$t/window.sh" <<'W'
# Waits up to 40 s for the window, then for its page: an empty window has a handful of colours, the page has more.
# Only the end of the picture is read (960x600 points of 4 bytes): the file starts with a colour table.
"$1" & app=$!
for ((i = 0; i < 40; i++)); do
    sleep 1
    kill -0 "$app" 2>/dev/null || { echo "$1 ended"; exit 1; }
    xwininfo -name dsdbox > /dev/null 2>&1 || continue
    colours=$(xwd -silent -name dsdbox 2>/dev/null | tail -c 2304000 | od -An -v -tx4 -w4 | sort -u | wc -l)
    echo "window after $((i + 1)) s, $colours colours"
    [[ $colours -lt 100 ]] || { kill "$app"; exit 0; }
done
exit 1
W
# Its own process group, so that nothing of it is left when the program is removed.
set -m
env HOME="$t/home" XDG_RUNTIME_DIR="$t/home" timeout 90 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" \
    bash "$t/window.sh" "$1" & gui=$!
set +m
wait "$gui"
