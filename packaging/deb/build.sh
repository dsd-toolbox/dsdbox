#!/bin/sh
# Build DEBs in a Debian 13 container with make-debs.sh. Output: packaging/dist/deb/. Needs packaging/stage.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
podman run --rm --cpus 3 --memory 6g -v "$here":/pkg:Z -w /pkg docker.io/library/debian:13 deb/make-debs.sh
