#!/usr/bin/env bash
# Run a script inside a throw-away macOS VM and bring a result folder back.
# MAC_TRY_SSH is an ssh command with a forced command (vmctl: list, up, exec, down). The caller sets it; no workflow
# does so yet, because the CI has no macOS job.
#   mac-run.sh SCRIPT [FETCH_DIR]    copy the checkout in, run `sh SCRIPT` there, copy the files of FETCH_DIR (one plain
#                                    folder name, no subfolders inside) back to ./FETCH_DIR; the VM is always removed.
# The VM contains the build, so its archive is not trusted: it is unpacked in an empty temporary folder, and only the
# regular files directly in FETCH_DIR reach the checkout.
# Exit: the script's status; 2 wrong use; 70 the Mac is not reachable; 71 the VM did not start or the copy in failed;
#       72 the script passed but its result folder could not be brought back, or it is empty.
# Environment: MAC_TRY_SSH (required), MAC_TRY_TIMEOUT (seconds, default 3000), MAC_IMAGE (default macos-15).
set -u -o pipefail
script=${1:?usage: mac-run.sh SCRIPT [FETCH_DIR]}
fetch=${2:-}
image=${MAC_IMAGE:-macos-15}
case $fetch in
  .* | -* | *[!A-Za-z0-9._-]*) echo "mac-run: FETCH_DIR must be one plain folder name: $fetch" >&2; exit 2 ;;
esac
if [ -n "$fetch" ] && { [ -L "$fetch" ] || [ -n "$(ls -A -- "$fetch" 2>/dev/null)" ]; }; then
  echo "mac-run: ./$fetch is a link or is not empty; old files would mix with the new ones" >&2
  exit 2
fi
if [ -z "${MAC_TRY_SSH:-}" ]; then
  echo "mac-run: MAC_TRY_SSH is not set; nothing ran" >&2
  exit 70
fi
SSH=$MAC_TRY_SSH
limit=${MAC_TRY_TIMEOUT:-3000}
# shellcheck disable=SC2086
vm() { $SSH "$@"; }
vm list >/dev/null 2>&1 || { echo "mac-run: the Mac is not reachable; nothing ran" >&2; exit 70; }
out=$(vm up "$image" 2>&1) || { echo "mac-run: the VM did not start: $out" >&2; exit 71; }
name=$(printf '%s\n' "$out" | grep -oE 'vm-[0-9a-f]{8}' | head -n1)
[ -n "$name" ] || { echo "mac-run: no VM name in: $out" >&2; exit 71; }
tmp=
# shellcheck disable=SC2329  # called by the trap
cleanup() {
  [ -z "$tmp" ] || rm -rf -- "$tmp"
  vm down "$name" >/dev/null 2>&1 || echo "mac-run: down $name failed" >&2
}
trap cleanup EXIT
trap 'exit 143' INT TERM
echo "== mac-run: image $image, VM $name"
tar -cf - --exclude=.git --exclude=target . | vm exec "$name" sh -c 'mkdir -p work && tar -xf - -C work' || { echo "mac-run: copy in failed" >&2; exit 71; }
# shellcheck disable=SC2086
timeout "$limit" $SSH exec "$name" sh -c "cd work && sh $script"
rc=$?

bring_back() {
  tmp=$(mktemp -d) || return 1
  vm exec "$name" sh -c "cd work && tar -cf - $fetch" | tar -xf - -C "$tmp" || return 1
  [ -d "$tmp/$fetch" ] && [ ! -L "$tmp/$fetch" ] || return 1
  [ -n "$(find "$tmp/$fetch" -mindepth 1 -maxdepth 1 -type f -print -quit)" ] || return 1
  mkdir -p "$fetch" && find "$tmp/$fetch" -mindepth 1 -maxdepth 1 -type f -exec cp -t "$fetch" -- {} +
}
if [ -n "$fetch" ] && ! bring_back; then
  echo "mac-run: fetch of $fetch failed, or it holds no files" >&2
  [ "$rc" -ne 0 ] || rc=72
fi
exit "$rc"
