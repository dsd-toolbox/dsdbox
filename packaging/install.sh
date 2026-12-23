#!/bin/sh
# dsdbox installer.
#   curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/latest/download/install.sh | sh
#   ... | sh -s -- --system          install to /usr/local (uses sudo)
#   ... | sh -s -- --uninstall       remove (add --system for /usr/local)
#   ... | sh -s -- --version latest    newest non-prerelease (default is 0.1.0-beta.1)
# For testing, DSDTB_BASE_URL overrides the download location (file:// or http://).
set -eu

repo=dsd-toolbox/dsdbox
mode=user
action=install
version=0.1.0-beta.1

while [ $# -gt 0 ]; do
    case $1 in
        --system) mode=system ;;
        --uninstall) action=uninstall ;;
        --version) shift; version=${1:?--version needs a value} ;;
        -h|--help) sed -n '2,7p' "$0" 2>/dev/null || true; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

if [ "$mode" = system ]; then
    prefix=/usr/local
    if [ "$(id -u)" -eq 0 ]; then sudo=; else sudo=sudo; fi
else
    prefix=$HOME/.local
    sudo=
fi

files="bin/dsdbox-gui bin/dsdbox share/applications/io.github.dsd_toolbox.dsdbox.desktop share/metainfo/io.github.dsd_toolbox.dsdbox.metainfo.xml"

for s in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do files="$files share/icons/hicolor/$s/apps/io.github.dsd_toolbox.dsdbox.png"; done
files="$files share/icons/hicolor/scalable/apps/io.github.dsd_toolbox.dsdbox.svg"
files="$files share/man/man1/dsdbox.1 share/bash-completion/completions/dsdbox share/zsh/site-functions/_dsdbox"
files="$files share/fish/vendor_completions.d/dsdbox.fish share/dsdbox/completions/_dsdbox.ps1"
for c in copy upsample convert measure info isrc-submit settings; do files="$files share/man/man1/dsdbox-$c.1"; done

if [ "$action" = uninstall ]; then
    for f in $files; do $sudo rm -f "$prefix/$f"; done
    echo "Removed dsdbox from $prefix"
    exit 0
fi

case $(uname -s) in
    Linux) os=linux ;;
    *) echo "This installer supports Linux only. On macOS and Windows use the installer from the releases page." >&2; exit 1 ;;
esac
case $(uname -m) in
    x86_64|amd64) arch=x86_64 ;;
    aarch64|arm64) arch=aarch64 ;;
    *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

if [ -n "${DSDTB_BASE_URL:-}" ]; then
    base=$DSDTB_BASE_URL
elif [ "$version" = latest ]; then
    base=https://github.com/$repo/releases/latest/download
else
    base=https://github.com/$repo/releases/download/v$version
fi

if [ "$version" = latest ]; then
    pattern="dsdbox-*-$arch-$os.tar.gz"
else
    pattern="dsdbox-$version-$arch-$os.tar.gz"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

fetch() { curl -fsSL -o "$2" "$1"; }

echo "Downloading checksums from $base"
fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"

# shellcheck disable=SC2086  # the pattern is a glob for grep, not for the shell
line=$(grep -E "  $(printf '%s' "$pattern" | sed 's/[.]/[.]/g; s/\*/[0-9A-Za-z.+-]*/')\$" "$tmp/SHA256SUMS" | tail -n 1 || true)
[ -n "$line" ] || { echo "no $arch $os tarball listed in SHA256SUMS" >&2; exit 1; }
tarball=${line##*  }

echo "Downloading $tarball"
fetch "$base/$tarball" "$tmp/$tarball"
(cd "$tmp" && printf '%s\n' "$line" | sha256sum -c -) || { echo "checksum mismatch, nothing installed" >&2; exit 1; }

tar -C "$tmp" -xzf "$tmp/$tarball"
src=$tmp/${tarball%.tar.gz}
for f in $files; do
    $sudo install -D -m "$(if [ "${f#bin/}" != "$f" ]; then echo 755; else echo 644; fi)" "$src/$f" "$prefix/$f"
done

echo "Installed to $prefix (bin/dsdbox-gui, bin/dsdbox, man pages and shell completions)"
case ":$PATH:" in *":$prefix/bin:"*) ;; *) echo "Add $prefix/bin to your PATH to run them." ;; esac
