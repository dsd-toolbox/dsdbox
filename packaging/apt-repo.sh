#!/bin/bash
# Builds the signed apt repository tree (#74) with apt-ftparchive (apt-utils; reprepro keeps one version per package):
#   packaging/apt-repo.sh SITE DEBDIR KEYID
# SITE is the tree to publish (the gh-pages checkout; may be empty). Every .deb already in
# SITE/pool stays, the .deb files in DEBDIR are added, and dists/ and pool/ are rebuilt from
# them, so older versions stay installable. KEYID is a key in the current GnuPG home
# (GNUPGHOME) that signs Release (InRelease and Release.gpg). One suite, "stable", for every
# release the package supports (it is the same package on all of them; see
# docs/install.md). Pre-releases (0.1.0~beta.1) are in the same suite: apt sorts 0.1.0~beta.1 below 0.1.0, so a beta upgrades to the final release. The public key is written to SITE/dsd-toolbox-archive-keyring.asc, with
# dsd-toolbox.sources, the file users copy to /etc/apt/sources.list.d/. APT_URL is where SITE is
# served (default: the project's GitHub Pages). APT_KEY_FPR, when set, is the full fingerprint
# the signing key must have (the one in the guide); another key fails the build. Needs
# apt-ftparchive (package apt-utils) and gpg.
set -euo pipefail
site=$1 debdir=$2 keyid=$3
url=${APT_URL:-https://dsd-toolbox.github.io/dsd-toolbox-app}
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

# Old pool first, then the new files; a file name present in both must be the same bytes.
while IFS= read -r -d '' f; do cp -n "$f" "$work/in/"; done < <(find "$site/pool" -name '*.deb' -print0 2>/dev/null)
while IFS= read -r -d '' f; do
    if [[ -e $work/in/${f##*/} ]]; then
        cmp -s "$f" "$work/in/${f##*/}" || fail "${f##*/} is in the pool with other contents"
    else
        cp "$f" "$work/in/"
    fi
done < <(find "$debdir" -maxdepth 1 -name 'dsd-toolbox*.deb' -print0)
compgen -G "$work/in/dsd-toolbox*.deb" >/dev/null || fail "no dsd-toolbox .deb files"

# Every .deb stays in the pool, so every version is in the index (apt-ftparchive lists them all).
pool=$work/repo/pool/main/d/dsd-toolbox
mkdir -p "$pool"
cp "$work/in"/dsd-toolbox*.deb "$pool/"
dist=$work/repo/dists/stable
mkdir -p "$dist/main/binary-amd64"
(cd "$work/repo" && apt-ftparchive --arch amd64 packages pool > dists/stable/main/binary-amd64/Packages)
gzip -9nk "$dist/main/binary-amd64/Packages"
(cd "$dist" && apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=dsd-toolbox \
    -o APT::FTPArchive::Release::Label=dsd-toolbox \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Architectures="amd64" \
    -o APT::FTPArchive::Release::Components=main \
    -o APT::FTPArchive::Release::Description="DSD Toolbox packages" \
    release . > ../Release.tmp) && mv "$dist/../Release.tmp" "$dist/Release"
gpg --batch --yes --default-key "$keyid" --clearsign -o "$dist/InRelease" "$dist/Release"
gpg --batch --yes --default-key "$keyid" --armor --detach-sign -o "$dist/Release.gpg" "$dist/Release"

rm -rf "$site/dists" "$site/pool"
cp -r "$work/repo/dists" "$work/repo/pool" "$site/"
gpg --batch --yes --armor --export "$keyid" > "$site/dsd-toolbox-archive-keyring.asc"
[[ -s $site/dsd-toolbox-archive-keyring.asc ]] || fail "public key not exported"
cat > "$site/dsd-toolbox.sources" <<SRC
Types: deb
URIs: $url
Suites: stable
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/dsd-toolbox-archive-keyring.asc
SRC
touch "$site/.nojekyll"
cat > "$site/index.html" <<'HTML'
<!doctype html><title>DSD Toolbox apt repository</title>
<p>This is the apt repository of <a href="https://github.com/dsd-toolbox/dsd-toolbox-app">DSD Toolbox</a>.
How to use it: <a href="https://github.com/dsd-toolbox/dsd-toolbox-app/blob/main/docs/install.md">the install guide</a>.
HTML
# The tree verifies against its own public key.
vhome=$(mktemp -d)
gpg --homedir "$vhome" --batch --import "$site/dsd-toolbox-archive-keyring.asc" 2>/dev/null
gpg --homedir "$vhome" --batch --verify "$site/dists/stable/InRelease" >/dev/null 2>&1 || fail "InRelease does not verify"
rm -rf "$vhome"
echo "apt repository in $site: $(cd "$site" && find pool -name '*.deb' | sort | tr '\n' ' ')"
