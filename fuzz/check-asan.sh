#!/usr/bin/env bash
# After a fuzz build: fails when libFLAC or libogg was built without AddressSanitizer, which the fuzz run itself
# would not show.
set -euo pipefail
cd "$(dirname "$0")"
for lib in libFLAC.a libogg.a; do
  mapfile -t found < <(find target -name "$lib")
  [ "${#found[@]}" -gt 0 ] || { echo "$lib: not found in fuzz/target" >&2; exit 1; }
  for f in "${found[@]}"; do
    n=$(nm "$f" 2>/dev/null | grep -c __asan_report || true)
    echo "$f: $n references to __asan_report"
    [ "$n" -gt 0 ] || { echo "$f was built without AddressSanitizer" >&2; exit 1; }
  done
done
