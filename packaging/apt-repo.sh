#!/bin/bash
# Builds the signed apt repository tree (#74) with apt-ftparchive (apt-utils; reprepro keeps one version per package):
#   packaging/apt-repo.sh SITE DEBDIR KEYID
# SITE is the tree to publish (the gh-pages checkout; may be empty). Every .deb already in
# SITE/pool stays, the .deb files in DEBDIR are added, and dists/ and pool/ are rebuilt from
# them, so older versions stay installable. KEYID is a key in the current GnuPG home
# (GNUPGHOME) that signs Release (InRelease and Release.gpg). One suite, "stable", for every
# release the package supports (it is the same package on all of them; see
# docs/install.md). Pre-releases (0.1.0~beta.1) are in the same suite: apt sorts 0.1.0~beta.1 below 0.1.0, so a beta upgrades to the final release. The public key is written to SITE/dsdbox-archive-keyring.asc, with
# dsdbox.sources, the file users copy to /etc/apt/sources.list.d/. APT_URL is where SITE is
# served (default: the project's GitHub Pages). APT_KEY_FPR, when set, is the full fingerprint
# the signing key must have (the one in the guide); another key fails the build. Needs
# apt-ftparchive (package apt-utils) and gpg.
# The old pool is checked before it is signed again: its InRelease must be signed by KEYID, and every .deb must be the file
# that the signed index names. Write access to the branch alone therefore gets nothing signed. A new signing key needs a
# new, empty SITE. Test: packaging/test-apt-repo.sh.
set -euo pipefail
site=$1 debdir=$2 keyid=$3
url=${APT_URL:-https://dsd-toolbox.github.io/dsdbox}
fail() { echo "FAIL: $*" >&2; exit 1; }
[[ $keyid =~ ^[0-9A-Fa-f]{16,40}$ ]] || fail "KEYID is not a key id or fingerprint"
if [[ -n ${APT_KEY_FPR:-} ]]; then
    want=$(tr -d ' ' <<< "$APT_KEY_FPR" | tr a-f A-F)
    [[ $want =~ ^[0-9A-F]{40}$ ]] || fail "APT_KEY_FPR is not a full fingerprint"
    have=$(gpg --batch --with-colons --fingerprint "$keyid" | awk -F: '/^fpr/ {print $10; exit}' | tr a-f A-F)
    [[ $have == "$want" ]] || fail "the signing key's fingerprint is not the pinned one"
fi
command -v apt-ftparchive >/dev/null || fail "apt-ftparchive is not installed (package apt-utils)"
mkdir -p "$site"
site=$(cd "$site" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/in" "$work/repo"

# Old pool first (checked), then the new files; a file name present in both must be the same bytes.
if [[ -d $site/pool && -n $(find "$site/pool" -name '*.deb' -print -quit) ]]; then
    old=$site/dists/stable
    [[ -f $old/InRelease ]] || fail "the pool has packages but no InRelease"
    # A keyring with the signing key alone (its fingerprint is checked above), never the .asc of the branch. The text
    # that counts is the one gpg writes out as signed.
    mkdir -m 700 "$work/gpg"
    gpg --batch --export "$keyid" | gpg --homedir "$work/gpg" --batch --quiet --import
    gpg --homedir "$work/gpg" --batch --quiet --status-file "$work/status" --output "$work/Release" --decrypt "$old/InRelease" \
        2>/dev/null || fail "the old InRelease is not signed by the signing key"
    grep -q '^\[GNUPG:\] VALIDSIG ' "$work/status" || fail "the old InRelease is not signed by the signing key"
    want=$(awk '/^[^ ]/ {s = ($1 == "SHA256:")} s && $3 == "main/binary-amd64/Packages" {print $1}' "$work/Release")
    [[ $want =~ ^[0-9a-f]{64}$ ]] || fail "the old InRelease names no index"
    cp "$old/main/binary-amd64/Packages" "$work/Packages"
    [[ $(sha256sum < "$work/Packages") == "$want  -" ]] || fail "the old index is not the signed one"
    # "SHA256 path" of every package in the signed index
    awk '$1 == "Filename:" {f = $2} $1 == "SHA256:" {h = $2} /^$/ {if (f) print h, f; f = h = ""} END {if (f) print h, f}' \
        "$work/Packages" > "$work/listed"
    # The signed list says which files are taken; names found in the pool are never used, only counted.
    form='^pool/main/d/dsdbox/[A-Za-z0-9.+~_-]+\.deb$'
    while read -r want path; do
        [[ $path =~ $form ]] || fail "the signed index names an unexpected path"
        n=${path##*/}
        [[ ! -e $work/in/$n ]] || fail "$n is in the signed index twice"
        [[ -f $site/$path ]] || fail "$path of the signed index is missing from the pool"
        cp "$site/$path" "$work/in/$n"
        h=$(sha256sum < "$work/in/$n")
        [[ ${h%% *} == "$want" ]] || fail "$path is not the file the signed index names"
    done < "$work/listed"
    [[ $(find "$site/pool" -name '*.deb' -print0 | tr -cd '\0' | wc -c) -eq $(wc -l < "$work/listed") ]] \
        || fail "the pool has a package that the signed index does not name"
fi
while IFS= read -r -d '' f; do
    if [[ -e $work/in/${f##*/} ]]; then
        cmp -s "$f" "$work/in/${f##*/}" || fail "${f##*/} is in the pool with other contents"
    else
        cp "$f" "$work/in/"
    fi
done < <(find "$debdir" -maxdepth 1 -name 'dsdbox*.deb' -print0)
compgen -G "$work/in/dsdbox*.deb" >/dev/null || fail "no dsdbox .deb files"

# Every .deb stays in the pool, so every version is in the index (apt-ftparchive lists them all).
pool=$work/repo/pool/main/d/dsdbox
mkdir -p "$pool"
cp "$work/in"/dsdbox*.deb "$pool/"
dist=$work/repo/dists/stable
mkdir -p "$dist/main/binary-amd64"
(cd "$work/repo" && apt-ftparchive --arch amd64 packages pool > dists/stable/main/binary-amd64/Packages)
gzip -9nk "$dist/main/binary-amd64/Packages"
(cd "$dist" && apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=dsdbox \
    -o APT::FTPArchive::Release::Label=dsdbox \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Architectures="amd64" \
    -o APT::FTPArchive::Release::Components=main \
    -o APT::FTPArchive::Release::Description="dsdbox packages" \
    release . > ../Release.tmp) && mv "$dist/../Release.tmp" "$dist/Release"
gpg --batch --yes --default-key "$keyid" --clearsign -o "$dist/InRelease" "$dist/Release"
gpg --batch --yes --default-key "$keyid" --armor --detach-sign -o "$dist/Release.gpg" "$dist/Release"

rm -rf "$site/dists" "$site/pool"
cp -r "$work/repo/dists" "$work/repo/pool" "$site/"
gpg --batch --yes --armor --export "$keyid" > "$site/dsdbox-archive-keyring.asc"
[[ -s $site/dsdbox-archive-keyring.asc ]] || fail "public key not exported"
cat > "$site/dsdbox.sources" <<SRC
Types: deb
URIs: $url
Suites: stable
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/dsdbox-archive-keyring.asc
SRC
touch "$site/.nojekyll"
cat > "$site/index.html" <<'HTML'
<!doctype html><title>dsdbox apt repository</title>
<p>This is the apt repository of <a href="https://github.com/dsd-toolbox/dsdbox">dsdbox</a>.
How to use it: <a href="https://github.com/dsd-toolbox/dsdbox/blob/main/docs/install.md">the install guide</a>.
HTML
# The tree verifies against its own public key.
vhome=$(mktemp -d)
gpg --homedir "$vhome" --batch --import "$site/dsdbox-archive-keyring.asc" 2>/dev/null
gpg --homedir "$vhome" --batch --verify "$site/dists/stable/InRelease" >/dev/null 2>&1 || fail "InRelease does not verify"
rm -rf "$vhome"
echo "apt repository in $site: $(cd "$site" && find pool -name '*.deb' | sort | tr '\n' ' ')"
