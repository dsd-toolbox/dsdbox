#!/bin/bash
# Builds the Flatpak (packaging/flatpak/build.sh) from a debug build of both programs, installs it and starts it with
# `flatpak run`, on the Fedora CI image. Checks what the sandbox lets the app reach, a measurement up to its report, the
# message of the functions that need the network, and that the desktop app draws its window.
# The job's user is not root and the image has no flatpak: the tools are downloaded, their signatures checked, unpacked in a
# temporary folder and mounted as /usr in a namespace of their own. The container may not mount proc or devpts, so
# bwrap-shim.py binds the container's (its other changes are listed there). On a desktop with flatpak follow packaging/README.md instead.
set -euo pipefail
cd "$(dirname "$0")/.."
app=io.github.dsd_toolbox.dsdbox

if [[ ${1:-} != --inside ]]; then
  export CARGO_PROFILE_DEV_DEBUG=0
  target=${CARGO_TARGET_DIR:-target}
  work=$(mktemp -d)
  build=
  trap '[[ -z $build ]] || kill "$build" 2>/dev/null || true; chmod -R u+w "$work"; rm -rf "$work"' EXIT
  mkdir "$work"/{rpms,root,home,keys,etc}
  # The programs compile while the tools download.
  ci/desktop-shell-tests.sh cargo build --locked -p dsdbox -p dsdbox-gui > "$work/build.log" 2>&1 &
  build=$!
  mkdir -m 700 "$work/run"
  packages=(flatpak bubblewrap xdg-dbus-proxy dbus-daemon dbus-tools glycin-loaders shared-mime-info python3 bash coreutils
    findutils gawk grep sed procps-ng xorg-x11-server-Xvfb xkbcomp xwininfo)
  HOME="$work/home" dnf -y -q --setopt=install_weak_deps=False --setopt=retries=5 --setopt=max_parallel_downloads=10 \
    download --resolve --alldeps --arch=x86_64 --arch=noarch --destdir="$work/rpms" "${packages[@]}"
  for key in /etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-*; do
    rpmkeys --dbpath "$work/keys" --import "$key" 2>/dev/null || true
  done
  rpmkeys --dbpath "$work/keys" --define '_pkgverify_level all' --checksig "$work"/rpms/*.rpm > "$work/checksig" || {
    grep -v 'digests signatures OK$' "$work/checksig"
    exit 1
  }
  for rpm in "$work"/rpms/*.rpm; do rpm2archive -n - < "$rpm"; done |
    tar -xi --no-same-owner --delay-directory-restore -C "$work/root"
  chmod -R u+w "$work/root"
  usr=$work/root/usr
  mv "$usr/bin/bwrap" "$usr/libexec/bwrap-real"
  install -m755 ci/bwrap-shim.py "$usr/bin/bwrap"
  cp -r "$work/root/etc/." "$work/etc/" 2>/dev/null || true
  cp -r /etc/{passwd,group,hosts,resolv.conf,nsswitch.conf,pki,ssl} "$work/etc/" 2>/dev/null || true
  rm -rf "$work/etc/dconf" # names databases that are not there
  tools() {  # MODE COMMAND...: run a command with the unpacked tools as /usr
    local mode=$1; shift
    LD_LIBRARY_PATH="$usr/lib64" "$usr/libexec/bwrap-real" --bind / / --dev-bind /dev /dev "$mode" "$usr" /usr \
      --bind "$work/etc" /etc --unsetenv LD_LIBRARY_PATH --setenv PATH /usr/bin --setenv HOME "$work/home" \
      --setenv XDG_RUNTIME_DIR "$work/run" --die-with-parent "$@"
  }
  # What the packages' install scripts would have done.
  tools --bind sh -c 'gdk-pixbuf-query-loaders-64 --update-cache && update-mime-database /usr/share/mime'
  echo "tools ready after $SECONDS s"
  wait "$build" || { build=; tail -n 60 "$work/build.log"; exit 1; }
  build=
  echo "programs ready after $SECONDS s"
  packaging/stage.sh "$target/debug"
  tools --ro-bind "$PWD/ci/flatpak-test.sh" --inside "$work"
  exit
fi

work=$2
rc=0
ok() { echo "ok: $1"; }
bad() { echo "NOT OK: $1"; [[ ! -s $work/out ]] || tail -n 30 "$work/out" | sed 's/^/    /'; rc=1; }
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT
in_app() { timeout 60 flatpak run --command="$1" "${opts[@]}" "$app" "${@:2}" > "$work/out" 2>&1; }  # PROGRAM ARG...
opts=()

# The icon check starts a sandbox inside its sandbox, which hangs in this container: leave the outer one out.
# shellcheck disable=SC2016 # expanded by the script it writes
printf '#!/bin/sh\n[ "$1" != --sandbox ] || shift\nexec /usr/libexec/flatpak-validate-icon "$@"\n' > "$work/validate-icon"
chmod +x "$work/validate-icon"
export FLATPAK_VALIDATE_ICON=$work/validate-icon

flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y --noninteractive --no-related flathub org.gnome.Platform//51
echo "runtime ready after $SECONDS s"
packaging/flatpak/build.sh > "$work/out" 2>&1 || { bad "build"; exit 1; }
bundle=packaging/dist/$app-$(cat packaging/VERSION).flatpak
flatpak install --user -y --noninteractive "$bundle" > "$work/out" 2>&1 || { bad "install"; exit 1; }
ok "builds and installs"
exports=$HOME/.local/share/flatpak/exports/share
if grep -h '^MimeType=' "$exports/applications/$app.desktop" > "$work/out" && grep -q 'application/x-cd-image;' "$work/out" &&
  grep 'type="application/x-sacd-image"' "$exports/mime/packages/$app.xml" >> "$work/out" 2>&1
then ok "the desktop sees the file types of the entry and the SACD image type"; else bad "exported file types"; fi

# A session bus with stand-ins for the services: the sandbox may see two of the three names.
cat > "$work/bus.conf" <<XML
<busconfig><type>custom</type><listen>unix:path=$XDG_RUNTIME_DIR/bus</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
XML
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus DISPLAY=:9
dbus-daemon --config-file="$work/bus.conf" --nofork --nopidfile &
mkdir "$work/fb"
Xvfb "$DISPLAY" -screen 0 1100x720x24 -fbdir "$work/fb" -nolisten tcp > "$work/xvfb.log" 2>&1 &
for _ in {1..50}; do [[ ! -S $XDG_RUNTIME_DIR/bus || ! -S /tmp/.X11-unix/X9 ]] || break; sleep 0.2; done
stand_ins=()
for name in org.freedesktop.portal.Desktop org.freedesktop.Notifications org.freedesktop.FileManager1; do
  dbus-test-tool black-hole --name="$name" &
  stand_ins+=($!)
done
sleep 1

sees() {  # yes|no NAME: whether the app sees a service of the session bus
  local want=true
  [[ $1 == yes ]] || want=false
  in_app gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner "$2" || true
  if grep -q "^($want,)" "$work/out"; then ok "sees $2: $1"; else bad "sees $2: expected $1"; fi
}
sees yes org.freedesktop.portal.Desktop # without a permission of its own
sees yes org.freedesktop.Notifications
sees no org.freedesktop.FileManager1
# They never answer, and GTK waits for a portal that is there: without them the desktop app starts at once.
kill "${stand_ins[@]}"

music=$HOME/Music
mkdir -p "$music" "$HOME/private" "$HOME/.config"
# shellcheck disable=SC2016 # the file holds the variable
echo 'XDG_MUSIC_DIR="$HOME/Music"' > "$HOME/.config/user-dirs.dirs" # as a desktop session writes it
cp testdata/test-stereo-dsd64-1khz.dsf testdata/full-text.iso "$music/"
# shellcheck disable=SC2016 # expanded in the sandbox
if in_app sh -c 'test -d "$1" && ! test -e "$2"' sh "$music" "$HOME/private"; then ok "sees the Music folder, not the rest of the home folder"
else bad "home folder"; fi
if in_app cat /proc/net/dev && [[ $(grep -c : "$work/out") == 1 ]] && grep -q '^ *lo:' "$work/out"; then ok "has no network but loopback"
else bad "network"; fi

if in_app dsdbox --version && grep -q '^dsdbox ' "$work/out"; then ok "the command starts: $(cat "$work/out")"; else bad "--version"; fi
if in_app dsdbox measure -o "$music/report" "$music/test-stereo-dsd64-1khz.dsf" &&
  python3 -I -c 'import json, sys; assert json.load(open(sys.argv[1]))' "$music"/report/*.analysis.json 2>> "$work/out"
then ok "a measurement ends in a report that opens"; else bad "measure"; fi

# The functions that need the network say why they fail; everything else of a copy works.
text='this Flatpak has no network access'
if in_app dsdbox info 192.0.2.7:2002; then bad "PS3 without network: succeeded"
elif grep -q "$text" "$work/out"; then ok "a PS3 without network: $(tail -n 1 "$work/out")"; else bad "PS3 without network"; fi
if in_app dsdbox copy "$music/full-text.iso" --out "$music/copy" --mb-release 00000000-0000-0000-0000-000000000000 &&
  grep -q "$text" "$work/out" && [[ -n $(find "$music/copy" -name '*.dsf') ]]
then ok "a copy without network says so and uses the disc's own text"; else bad "copy without network"; fi
opts=(--share=network)
if in_app dsdbox info 127.0.0.1:9; then bad "PS3 with network allowed: succeeded"
elif grep -q 'cannot connect' "$work/out" && ! grep -q "$text" "$work/out"; then ok "with the network allowed the message is gone"
else bad "PS3 with network allowed"; fi
opts=()

# The desktop app: a window with a drawn page, and a second start that hands over to the first.
flatpak run --env=LIBGL_ALWAYS_SOFTWARE=1 --env=WEBKIT_DISABLE_DMABUF_RENDERER=1 "$app" > "$work/gui.log" 2>&1 &
gui=$!
colours() { python3 -I - "$work/fb/Xvfb_screen0" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()[-1100 * 720 * 4:]
print(len({data[i:i + 4] for i in range(0, len(data), 4)}))
PY
}
drawn=0
for _ in {1..60}; do
  sleep 1
  kill -0 "$gui" 2>/dev/null || break
  drawn=$(colours)
  if xwininfo -root -tree 2>/dev/null | grep -q '"dsdbox"' && ((drawn > 60)); then break; fi
done
cp "$work/gui.log" "$work/out"
if kill -0 "$gui" 2>/dev/null && xwininfo -root -tree | grep -q '"dsdbox"' && ((drawn > 60)); then
  ok "the desktop app draws its window ($drawn colours)"
  log=$HOME/.var/app/$app/data/$app/logs/dsdbox.log
  if in_app dsdbox-gui && grep -q 'second start' "$log" 2>> "$work/out"; then ok "a second start hands over to the open window"
  else cat "$log" >> "$work/out" 2>&1 || true; bad "second start"; fi
  # A file named by a second start reaches the page of the first: the page has asked for it.
  handed=
  if in_app dsdbox-gui "$music/full-text.iso"; then
    for _ in {1..20}; do ! grep -q 'the page opens the file of a start' "$log" || { handed=1; break; }; sleep 0.5; done
  fi
  if [[ -n $handed ]]; then ok "a file given to a second start opens in the open window"
  else cat "$log" >> "$work/out" 2>&1 || true; bad "second start with a file"; fi
else
  xwininfo -root -tree >> "$work/out" 2>&1 || true
  cat "$HOME/.var/app/$app/data/$app/logs/dsdbox.log" >> "$work/out" 2>&1 || true
  bad "the desktop app ($drawn colours)"
fi
flatpak kill "$app" 2>/dev/null || true
echo "done after $SECONDS s"
exit "$rc"
