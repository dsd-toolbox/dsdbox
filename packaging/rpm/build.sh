#!/bin/sh
# Build RPMs in a Fedora 45 container with package.sh. Output: packaging/dist/rpm/. Needs packaging/stage.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
podman run --rm --cpus 3 --memory 6g -v "$here":/pkg:Z -w /pkg registry.fedoraproject.org/fedora:45 rpm/package.sh
