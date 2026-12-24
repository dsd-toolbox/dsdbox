#!/bin/sh
# Print the sandbox permissions (finish-args) of the Flatpak manifest, one per line, for `flatpak build-finish`.
set -eu
manifest=$(dirname "$0")/io.github.dsd_toolbox.dsdbox.yml
args=$(sed -n '/^finish-args:/,/^[a-z]/s/^  - \(--[^ ]*\).*/\1/p' "$manifest")
[ -n "$args" ] || { echo "finish-args.sh: no finish-args in $manifest" >&2; exit 1; }
echo "$args"
