#!/bin/bash
# The browser suite of the desktop app's pages (apps/tauri/e2e) on the Fedora CI image, which has Node but no browser and
# where the job's user cannot install packages. Everything goes to a temporary folder: the two npm packages (checked
# against package-lock.json), Playwright's own Chromium, and the signed Fedora libraries and font that Chromium needs.
# On another machine: `npm ci && npx playwright-core install chromium-headless-shell && npm test` in apps/tauri/e2e.
set -euo pipefail
cd "$(dirname "$0")/../apps/tauri/e2e"

work=$(mktemp -d)
trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
mkdir "$work"/{rpms,root,home,keys,npm,fontcache}
export HOME="$work/home" PLAYWRIGHT_BROWSERS_PATH="$work/browser" NODE_PATH="$work/npm/node_modules"

node - package-lock.json > "$work/npm/list" <<'JS'
for (const [dir, p] of Object.entries(JSON.parse(require('fs').readFileSync(process.argv[2])).packages))
  if (dir) console.log(dir, p.resolved, p.integrity);
JS
while read -r dir url integrity; do
  curl -fsS --retry 3 --max-time 120 -o "$work/npm/package.tgz" "$url"
  # shellcheck disable=SC2016  # the ${...} are JavaScript
  node -e 'const [f, want] = process.argv.slice(1);
    const got = "sha512-" + require("crypto").createHash("sha512").update(require("fs").readFileSync(f)).digest("base64");
    if (got !== want) { console.error(`${f}: ${got}, not ${want}`); process.exit(1); }' "$work/npm/package.tgz" "$integrity"
  mkdir -p "$work/npm/$dir"
  tar -xzf "$work/npm/package.tgz" --strip-components=1 --no-same-owner -C "$work/npm/$dir"
done < "$work/npm/list"

(
  packages=(nss nspr at-spi2-atk at-spi2-core atk dbus-libs glib2 libX11 libXcomposite libXdamage libXext libXfixes
    libXrandr mesa-libgbm libxcb libxkbcommon alsa-lib systemd-libs dejavu-sans-fonts)
  dnf -y -q --setopt=install_weak_deps=False --setopt=retries=5 --setopt=cachedir="$work/home/dnf" --setopt=logdir="$work/home" \
    download --resolve --arch x86_64 --arch noarch --destdir="$work/rpms" "${packages[@]}"
  # `dnf download` does not check signatures: accept only packages signed with the image's own Fedora keys.
  for key in /etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-*; do
    rpmkeys --dbpath "$work/keys" --import "$key" 2>/dev/null || true
  done
  rpmkeys --dbpath "$work/keys" --define '_pkgverify_level all' --checksig "$work"/rpms/*.rpm > "$work/checksig" || {
    grep -v 'digests signatures OK$' "$work/checksig"
    exit 1
  }
  rm -f "$work"/rpms/glibc-*.rpm # keep the image's own C library
  for rpm in "$work"/rpms/*.rpm; do
    rpm2archive -n - < "$rpm" | tar -x --no-same-owner --delay-directory-restore -C "$work/root"
    chmod -R u+w "$work/root"
  done
) & libraries=$!
node "$NODE_PATH/playwright-core/cli.js" install chromium-headless-shell > "$work/browser.log" 2>&1 || {
  tail -20 "$work/browser.log"
  exit 1
}
wait "$libraries"

cat > "$work/fonts.conf" <<XML
<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig><dir>$work/root/usr/share/fonts</dir><cachedir>$work/fontcache</cachedir></fontconfig>
XML
echo "browser ready after ${SECONDS} s"
FONTCONFIG_FILE="$work/fonts.conf" LD_LIBRARY_PATH="$work/root/usr/lib64" node --test --test-reporter=spec ui.test.js
