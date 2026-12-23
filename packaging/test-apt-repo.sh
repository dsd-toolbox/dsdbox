#!/bin/bash
# Test of apt-repo.sh with a throwaway key: a changed old pool must fail and sign nothing, an untouched one must pass.
# Needs gpg. A stand-in for apt-ftparchive writes the same index layout, so the test runs without Debian tools and the
# packages can be plain files; what it tests is the check of the old pool, not apt-ftparchive.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# short: the path of gpg-agent's socket has a length limit
t=$(mktemp -d /tmp/apt.XXXXXX)
export GNUPGHOME=$t/g
trap 'gpgconf --kill gpg-agent || :; GNUPGHOME=$t/g2 gpgconf --kill gpg-agent || :; rm -rf "$t"' EXIT
mkdir -m 700 "$t/g" "$t/g2"
mkdir "$t/bin" "$t/new1" "$t/new2" "$t/none"

cat > "$t/bin/apt-ftparchive" <<'STUB'
#!/bin/bash
set -euo pipefail
for a in "$@"; do case $a in packages|release) mode=$a ;; esac; done
if [[ $mode == packages ]]; then
    find "${@: -1}" -name '*.deb' | sort | while read -r f; do
        n=${f##*/}
        printf 'Package: %s\nFilename: %s\nSize: %s\nSHA256: %s\n\n' "${n%%_*}" "$f" "$(stat -c %s "$f")" "$(sha256sum < "$f" | cut -d' ' -f1)"
    done
else
    for h in SHA1 SHA256; do
        echo "$h:"
        find . -type f | sed 's|^\./||' | sort | while read -r f; do
            printf ' %s %16s %s\n' "$("${h,,}sum" < "$f" | cut -d' ' -f1)" "$(stat -c %s "$f")" "$f"
        done
    done
fi
STUB
chmod +x "$t/bin/apt-ftparchive"
PATH=$t/bin:$PATH

newkey() {
    gpg --batch --quiet --passphrase '' --quick-generate-key "$1 <test@example.invalid>" ed25519 sign never 2>/dev/null
    gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr/ {print $10; exit}'
}
key=$(newkey release)
other=$(GNUPGHOME=$t/g2 newkey other)
export APT_KEY_FPR=$key

echo one > "$t/new1/dsdbox_1_amd64.deb"
echo cli > "$t/new1/dsdbox-cli_1_amd64.deb"
echo two > "$t/new2/dsdbox_2_amd64.deb"
"$here/apt-repo.sh" "$t/good" "$t/new1" "$key" > /dev/null
pool=pool/main/d/dsdbox

rc=0
refused() {  # NAME: apt-repo.sh must fail on $t/site and leave it as it was
    cp -r "$t/site" "$t/before"
    if "$here/apt-repo.sh" "$t/site" "$t/new2" "$key" > "$t/out" 2>&1; then
        echo "NOT OK: $1: accepted"; rc=1
    elif ! grep -q '^FAIL: ' "$t/out"; then
        echo "NOT OK: $1: stopped for another reason:"; cat "$t/out"; rc=1
    elif ! diff -r "$t/site" "$t/before" > /dev/null; then
        echo "NOT OK: $1: the tree was changed"; rc=1
    else
        echo "ok: $1 ($(grep '^FAIL: ' "$t/out"))"
    fi
    rm -rf "$t/site" "$t/before"
}

cp -r "$t/good" "$t/site"; echo evil > "$t/site/$pool/dsdbox-x_9_amd64.deb"
refused "an added package"
cp -r "$t/good" "$t/site"; echo evil > "$t/site/$pool/dsdbox_1_amd64.deb"
refused "a changed package"
cp -r "$t/good" "$t/site"; rm "$t/site/$pool/dsdbox-cli_1_amd64.deb"
refused "a removed package"
# The second line of this folder name and the file name below it read like a line of the signed index.
cp -r "$t/good" "$t/site"
h=$(sha256sum < "$t/site/$pool/dsdbox_1_amd64.deb")
trick="$t/site/pool/x"$'\n'"${h%% *} $pool"
mkdir -p "$trick"; rm "$t/site/$pool/dsdbox_1_amd64.deb"; echo evil > "$trick/dsdbox_1_amd64.deb"
refused "a changed package below a folder name with a newline"
cp -r "$t/good" "$t/site"; mkdir -p "$trick"; echo evil > "$trick/dsdbox_1_amd64.deb"
refused "the same with the real package in place"
cp -r "$t/good" "$t/site"; echo evil > "$t/site/$pool/dsdbox-x_9_amd64.deb"
(cd "$t/site" && apt-ftparchive packages pool > dists/stable/main/binary-amd64/Packages)
refused "an added package with its own index"
(
    # a consistent tree, signed by another key and carrying that key's .asc
    export GNUPGHOME=$t/g2 APT_KEY_FPR=$other
    "$here/apt-repo.sh" "$t/site" "$t/new1" "$other" > /dev/null
)
refused "a tree signed by another key"
cp -r "$t/good" "$t/site"; rm "$t/site/dists/stable/InRelease"
refused "no InRelease"
cp -r "$t/good" "$t/site"; gpg --batch --quiet --yes --store -o "$t/site/dists/stable/InRelease" "$t/good/dists/stable/Release"
refused "an InRelease without a signature"

cp -r "$t/good" "$t/site"
"$here/apt-repo.sh" "$t/site" "$t/new2" "$key" > "$t/out" 2>&1 || { cat "$t/out"; rc=1; }
for f in dsdbox_1 dsdbox-cli_1 dsdbox_2; do
    grep -qx "Filename: $pool/${f}_amd64.deb" "$t/site/dists/stable/main/binary-amd64/Packages" || { echo "NOT OK: $f is not in the new index"; rc=1; }
done
"$here/apt-repo.sh" "$t/site" "$t/none" "$key" > /dev/null || { echo "NOT OK: a second run on the new tree failed"; rc=1; }
[[ $rc -eq 0 ]] && echo "ok: an untouched tree takes a new version, twice"
exit $rc
