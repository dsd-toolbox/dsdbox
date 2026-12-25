#!/bin/bash
# Test of install.sh, run the way a user runs it (piped into sh, in an empty home folder) against a local release:
#   packaging/test-install.sh DIR
# DIR holds the built dsdbox and dsdbox-extras (target/release). The archive is made by stage.sh and tarball.sh in a copy
# of this folder. Without DIR/dsdbox-gui a stand-in takes its place: the desktop app is installed here, never started.
# Installs, starts the command, measures a file up to the written report, uninstalls; then every refusal: each must
# fail and install nothing. Needs no root and no network; --system runs with a stand-in for sudo that only notes its calls.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: test-install.sh DIR" >&2; exit 2; }
bins=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
rc=0
ok() { echo "ok: $1"; }
bad() { echo "NOT OK: $1"; [[ ! -f $t/out ]] || sed 's/^/    /' "$t/out"; rc=1; }

mkdir "$t/pkg" "$t/bins"
cp -r "$here"/{VERSION,install.sh,stage.sh,tarball.sh,data} "$t/pkg/"
mkdir "$t/docs"
cp "$here/../docs/third-party-notices.md" "$t/docs/"  # stage.sh takes it from there
cp "$bins/dsdbox" "$t/bins/"
cp -r "$bins/dsdbox-extras" "$t/bins/"
if [[ -f $bins/dsdbox-gui ]]; then cp "$bins/dsdbox-gui" "$t/bins/"
else echo "note: no dsdbox-gui in $1, a stand-in is packed"; printf '#!/bin/sh\nexit 0\n' > "$t/bins/dsdbox-gui"; fi
"$t/pkg/stage.sh" "$t/bins" > /dev/null
"$t/pkg/tarball.sh" "$(uname -m)-linux" > /dev/null
rel=$t/pkg/dist
name=dsdbox-$(cat "$here/VERSION")-$(uname -m)-linux
[[ -f $rel/$name.tar.gz ]] || { echo "NOT OK: no archive $name.tar.gz"; exit 1; }

home=$t/home
path=/usr/bin:/bin
script=$here/install.sh
run() {  # [ARG...]: the installer from standard input, output in $t/out
    env -i HOME="$home" PATH="$path" DSDTB_BASE_URL="file://$rel" sh -s -- "$@" < "$script" > "$t/out" 2>&1
}
fresh() { rm -rf "$home"; mkdir "$home"; }
installed() { (cd "$home/.local" 2>/dev/null && find . -type f | sort) || :; }
refused() {  # NAME TEXT [ARG...]: must fail, say TEXT and leave the home folder empty
    local what=$1 text=$2; shift 2
    fresh
    if run "$@"; then bad "$what: accepted"
    elif ! grep -q -- "$text" "$t/out"; then bad "$what: stopped for another reason"
    elif [[ -n $(ls -A "$home") ]]; then bad "$what: something was installed"
    else ok "$what"; fi
}

# Install, start, one measurement up to the report, uninstall.
fresh
if run; then ok "installs"; else bad "installs"; fi
if [[ $(head -n 1 "$t/out") == "This installs dsdbox"* ]]; then ok "says first what it will do"; else bad "says first what it will do"; fi
tar -tzf "$rel/$name.tar.gz" | grep -v '/$' | sed "s|^$name|.|" | sort > "$t/want"
if diff "$t/want" <(installed); then ok "every file of the archive is installed, and no other"; else bad "installed files differ from the archive"; fi
if cmp "$here/../docs/third-party-notices.md" "$home/.local/share/doc/dsdbox/third-party-notices.md" > "$t/out" 2>&1
then ok "the licence texts of libFLAC and libogg are installed"; else bad "third-party-notices.md"; fi
cmd=(env -i HOME="$home" PATH="$path" LC_ALL=C.UTF-8 "$home/.local/bin/dsdbox")
if "${cmd[@]}" --version > "$t/out" 2>&1 && grep -q '^dsdbox ' "$t/out"; then ok "starts: $(cat "$t/out")"; else bad "--version"; fi
if "${cmd[@]}" --dump "$t/pages" > "$t/out" 2>&1 && [[ -n $(ls -A "$t/pages") ]]; then ok "the terminal app draws its pages"; else bad "--dump"; fi
mkdir "$t/report"
if "${cmd[@]}" measure -o "$t/report" "$here/../testdata/test-stereo-dsd64-1khz.dsf" > "$t/out" 2>&1 \
    && python3 -I -c 'import json, sys; assert json.load(open(sys.argv[1]))' "$t"/report/*.analysis.json 2>> "$t/out"
then ok "a measurement ends in a report that opens"; else bad "measure"; fi
echo mine > "$home/.local/bin/other"
echo mine > "$home/.local/share/man/man1/other.1"
if run --uninstall && [[ $(installed) == $'./bin/other\n./share/man/man1/other.1' ]]; then ok "uninstall removes its files and no other"; else bad "uninstall"; fi
fresh
if run --version latest && [[ -x $home/.local/bin/dsdbox ]]; then ok "--version latest finds the archive"; else bad "--version latest"; fi
fresh
if run --help && grep -q -- --uninstall "$t/out" && [[ -z $(ls -A "$home") ]]; then ok "--help through a pipe"; else bad "--help"; fi

# A version with other commands: the man pages come from the archive, so both ways round install and uninstall.
cp -r "$rel" "$t/keep"
mkdir "$t/other"
tar -C "$t/other" -xzf "$rel/$name.tar.gz"
man=$t/other/$name/share/man/man1
rm "$man/dsdbox-info.1"
echo new > "$man/dsdbox-new-command.1"
tar -C "$t/other" -czf "$rel/$name.tar.gz" "$name"
(cd "$rel" && sha256sum "$name.tar.gz" > SHA256SUMS)
fresh
if run && [[ -f $home/.local/share/man/man1/dsdbox-new-command.1 && ! -e $home/.local/share/man/man1/dsdbox-info.1 ]] \
    && run --uninstall && [[ -z $(installed) ]]
then ok "a version with other commands installs and uninstalls"; else bad "a version with other commands"; fi
rm -r "$rel"; mv "$t/keep" "$rel"

# Refusals.
refused "an unknown option" "unknown option" --sytem
refused "a version that is not in SHA256SUMS" "archive listed in SHA256SUMS" --version 9.9.9
cp -r "$rel" "$t/keep"
printf x >> "$rel/$name.tar.gz"
refused "a changed archive" "checksum mismatch"
rm "$rel/$name.tar.gz"
refused "a missing archive" "could not download"
mkdir "$t/cut"
tar -C "$t/cut" -xzf "$t/keep/$name.tar.gz"
rm "$t/cut/$name/share/man/man1/dsdbox.1"
tar -C "$t/cut" -czf "$rel/$name.tar.gz" "$name"
(cd "$rel" && sha256sum "$name.tar.gz" > SHA256SUMS)
refused "an archive that lacks a file" "the archive has no"
tar -C "$t/cut" -xzf "$t/keep/$name.tar.gz"
rm "$t/cut/$name"/share/man/man1/dsdbox-*.1
tar -C "$t/cut" -czf "$rel/$name.tar.gz" "$name"
(cd "$rel" && sha256sum "$name.tar.gz" > SHA256SUMS)
refused "an archive without the man pages of the commands" "the archive has no"
rm "$rel/SHA256SUMS"
refused "no SHA256SUMS" "could not download"
rm -r "$rel"; mv "$t/keep" "$rel"

# A download cut off at any line must do nothing. The last line alone calls main.
total=$(wc -l < "$here/install.sh")
script=$t/part
cut_ok=1
for ((n = 1; n < total; n++)); do
    head -n "$n" "$here/install.sh" > "$script"
    fresh
    run || :
    [[ -z $(ls -A "$home") ]] || { cut_ok=0; break; }
done
if [[ $cut_ok == 1 ]]; then ok "a script cut off at any of its lines installs nothing"; else bad "a script cut off after line $n installs"; fi
script=$here/install.sh

# --system: every privileged call goes through sudo and names /usr/local only. The stand-in runs nothing.
if [[ $(id -u) -ne 0 ]]; then
    mkdir "$t/fake"
    # shellcheck disable=SC2016  # expanded by the stand-in
    printf '#!/bin/sh\necho "$*" >> "%s"\n' "$t/calls" > "$t/fake/sudo"
    chmod +x "$t/fake/sudo"
    path=$t/fake:$path
    fresh
    if run --system && grep -q 'with sudo' "$t/out" && [[ -z $(ls -A "$home") ]] \
        && [[ $(grep -c '^install -D .* /usr/local/[^ ]*$' "$t/calls") -eq $(wc -l < "$t/want") ]] \
        && [[ $(wc -l < "$t/calls") -eq $(wc -l < "$t/want") ]]
    then ok "--system says it uses sudo, and uses it for the copies to /usr/local only"; else bad "--system"; fi
fi
exit $rc
