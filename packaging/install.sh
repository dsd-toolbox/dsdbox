#!/bin/sh
# dsdbox installer; usage() below lists the options.
#   curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/latest/download/install.sh | sh
# For testing, DSDTB_BASE_URL overrides the download location (file:// or http://).
# Everything runs from main, called on the last line, so a script cut off during the download does nothing.
# Test: packaging/test-install.sh.
set -eu

usage() {
    cat <<'USAGE'
dsdbox installer (Linux). Options, after `| sh -s --`:
  (none)               install to ~/.local
  --system             install to /usr/local (uses sudo, unless you are root)
  --uninstall          remove (add --system for /usr/local)
  --version VERSION    a version, or `latest` for the newest that is not a beta (default 0.1.0-beta.1)
  --help               this text
USAGE
}

fail() { echo "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || fail "$1 is needed and was not found, nothing changed"; }
fetch() { curl -fsSL -o "$2" "$1" || fail "could not download $1, nothing installed"; }

main() {
    repo=dsd-toolbox/dsdbox
    mode=user
    action=install
    version=0.1.0-beta.1

    while [ $# -gt 0 ]; do
        case $1 in
            --system) mode=system ;;
            --uninstall) action=uninstall ;;
            --version) shift; version=${1:?--version needs a value} ;;
            -h|--help) usage; exit 0 ;;
            *) echo "unknown option: $1" >&2; usage >&2; exit 2 ;;
        esac
        shift
    done

    sudo=
    if [ "$mode" = system ]; then
        prefix=/usr/local
        if [ "$(id -u)" -ne 0 ]; then sudo=sudo; need sudo; fi
    else
        prefix=${HOME:?HOME is not set}/.local
    fi

    files="bin/dsdbox-gui bin/dsdbox share/applications/io.github.dsd_toolbox.dsdbox.desktop share/metainfo/io.github.dsd_toolbox.dsdbox.metainfo.xml"
    for s in 16x16 24x24 32x32 48x48 64x64 128x128 256x256 512x512; do files="$files share/icons/hicolor/$s/apps/io.github.dsd_toolbox.dsdbox.png"; done
    files="$files share/icons/hicolor/scalable/apps/io.github.dsd_toolbox.dsdbox.svg"
    files="$files share/man/man1/dsdbox.1 share/bash-completion/completions/dsdbox share/zsh/site-functions/_dsdbox"
    files="$files share/fish/vendor_completions.d/dsdbox.fish share/dsdbox/completions/_dsdbox.ps1"
    files="$files share/doc/dsdbox/third-party-notices.md"
    # Each command has a man page dsdbox-COMMAND.1. They are taken from the archive (or, to uninstall, from the prefix),
    # not listed here: the commands differ between versions.
    pages=share/man/man1/dsdbox-

    if [ "$action" = uninstall ]; then
        echo "This removes the dsdbox programs, icons, man pages, shell completions and licence notices from $prefix${sudo:+ with sudo}. Settings and music stay."
        for f in $files; do $sudo rm -f "$prefix/$f"; done
        for f in "$prefix/$pages"*.1; do [ ! -f "$f" ] || $sudo rm -f "$f"; done
        echo "Removed dsdbox from $prefix"
        exit 0
    fi

    case $(uname -s) in
        Linux) os=linux ;;
        *) fail "This installer supports Linux only. On macOS and Windows use the installer from the releases page." ;;
    esac
    case $(uname -m) in
        x86_64|amd64) arch=x86_64 ;;
        aarch64|arm64) arch=aarch64 ;;
        *) fail "unsupported architecture: $(uname -m)" ;;
    esac
    for t in curl tar gzip sha256sum install; do need "$t"; done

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

    echo "This installs dsdbox ($version) into $prefix:"
    echo "  1. download the archive and SHA256SUMS from $base"
    echo "  2. check the archive against SHA256SUMS; stop if it differs"
    echo "  3. copy two programs, icons, man pages, shell completions and licence notices to $prefix/bin and $prefix/share${sudo:+ with sudo, which may ask for your password}"

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM

    fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"
    line=$(grep -E "  $(printf '%s' "$pattern" | sed 's/[.]/[.]/g; s/\*/[0-9A-Za-z.+-]*/')\$" "$tmp/SHA256SUMS" | tail -n 1 || true)
    [ -n "$line" ] || fail "no $arch $os archive listed in SHA256SUMS, nothing installed"
    tarball=${line##*  }

    echo "Downloading $tarball"
    fetch "$base/$tarball" "$tmp/$tarball"
    (cd "$tmp" && printf '%s\n' "$line" | sha256sum -c -) || fail "checksum mismatch, nothing installed"

    tar -C "$tmp" -xzf "$tmp/$tarball"
    src=$tmp/${tarball%.tar.gz}
    for f in "$src/$pages"*.1; do files="$files ${f#"$src/"}"; done
    for f in $files; do [ -f "$src/$f" ] || fail "the archive has no $f, nothing installed"; done
    for f in $files; do
        $sudo install -D -m "$(if [ "${f#bin/}" != "$f" ]; then echo 755; else echo 644; fi)" "$src/$f" "$prefix/$f"
    done

    echo "Installed to $prefix (bin/dsdbox-gui, bin/dsdbox, man pages and shell completions)"
    case ":$PATH:" in *":$prefix/bin:"*) ;; *) echo "Add $prefix/bin to your PATH to run them." ;; esac
    if command -v ldd >/dev/null 2>&1 && ldd "$prefix/bin/dsdbox-gui" 2>/dev/null | grep -q 'not found'; then
        echo "The desktop app (dsdbox-gui) needs WebKitGTK 4.1 and GTK 3, which are not all installed here. The dsdbox command works without them."
    fi
}

main "$@"
