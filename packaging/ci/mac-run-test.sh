#!/usr/bin/env bash
# Tests mac-run.sh against a fake Mac (a stub in place of MAC_TRY_SSH). No network, no VM.
set -eu
run=$(cd "$(dirname "$0")" && pwd)/mac-run.sh
top=$(mktemp -d)
trap 'rm -rf -- "$top"' EXIT

cat > "$top/stub" <<'S'
#!/usr/bin/env bash
# list | up IMAGE | exec NAME sh -c COMMAND | down NAME
case $1 in
  list) ;;
  up) echo vm-0123abcd ;;
  down) echo down >> "$STUB_DIR/down" ;;
  exec)
    case ${*: -1} in
      'mkdir'*) cat > /dev/null ;;
      *'tar -cf'*) [ "$STUB_FETCH" = fail ] && exit 1; cat "$STUB_DIR/$STUB_FETCH.tar" ;;
      *) exit "$STUB_BUILD" ;;
    esac ;;
esac
S
chmod +x "$top/stub"

# What the VM sends back.
mkdir -p "$top/vm/out" "$top/vm/.git" "$top/empty/out" "$top/link"
echo new > "$top/vm/out/app.dmg"
ln -s /etc/passwd "$top/vm/out/link"
echo altered > "$top/vm/.git/config"
ln -s "$top/vm/out" "$top/link/out"
tar -cf "$top/good.tar" -C "$top/vm" out .git/config
tar -cf "$top/empty.tar" -C "$top/empty" out
tar -cf "$top/link.tar" -C "$top/link" out

# check NAME WANTED_STATUS BUILD_STATUS FETCH: runs in a new checkout, whose .git/config must not change.
check() {
  repo=$top/repo-$1
  mkdir -p "$repo/.git"
  echo original > "$repo/.git/config"
  rm -f "$top/down"
  status=0
  (cd "$repo" && STUB_DIR=$top STUB_BUILD=$3 STUB_FETCH=$4 MAC_TRY_SSH=$top/stub bash "$run" build.sh out) > "$top/log" 2>&1 || status=$?
  [ "$status" = "$2" ] || { echo "FAIL $1: exit $status, wanted $2"; cat "$top/log"; exit 1; }
  [ "$(cat "$repo/.git/config")" = original ] || { echo "FAIL $1: .git/config was changed"; exit 1; }
  [ -e "$top/down" ] || { echo "FAIL $1: the VM was not removed"; exit 1; }
  echo "ok   $1 (exit $status)"
}
check good 0 0 good
[ "$(ls -A "$top/repo-good/out")" = app.dmg ] || { echo "FAIL good: out/ must hold app.dmg only"; exit 1; }
check fetch-fails 72 0 fail
check empty-result 72 0 empty
check result-is-a-link 72 0 link
check build-fails 5 5 good
check both-fail 5 5 fail

mkdir -p "$top/used/out"
echo old > "$top/used/out/old.dmg"
status=0
(cd "$top/used" && MAC_TRY_SSH=$top/stub bash "$run" build.sh out) > /dev/null 2>&1 || status=$?
[ "$status" = 2 ] || { echo "FAIL old files in out/: exit $status, wanted 2"; exit 1; }
echo "ok   old files in out/ (exit 2)"
