# Packaging

Version 0.1.0-beta.1 (file `VERSION`). App id io.github.dsd_toolbox.dsdbox, licence GPL-3.0-or-later.
Every Linux target repackages two release binaries, `dsdbox-gui` (GUI) and `dsdbox` (terminal).
Artefacts land in `packaging/dist/`. Run every command from the `packaging` folder.

## Which libFLAC

FLAC and Ogg FLAC output uses libFLAC. The binaries built here (and so the release `.rpm`, `.deb`, Flatpak, tarball,
Windows and macOS installers) bundle libFLAC and libogg: `libflac-sys` builds them with cmake, which the Ubuntu
container and the GitHub runners have. They are bundled on purpose: one binary serves every Linux target, and the
system library's soname differs between them (libFLAC.so.12 on Ubuntu 24.04, .14 on Debian 13 and Fedora 45). A package
that a distribution builds from source (`rpm/dsdbox-src.spec`, the COPR package) uses `--no-default-features` and links
the system libFLAC (`BuildRequires: pkgconfig(flac)`, the library is found by the ELF dependency). libFLAC 1.3.3 (RHEL 9,
Ubuntu 22.04) is enough: dsdbox writes 16 and 24 bit only (32-bit PCM needs 1.4). Licences: `docs/third-party-notices.md`.

## 0. Build and stage the binaries

    ./build-binaries.sh

It builds both release binaries in an Ubuntu 24.04 container (the oldest glibc of the Linux targets, so one build
serves every package: Debian 13, Ubuntu 24.04, Fedora 45 and the GNOME 51 Flatpak runtime) and stages them in
`packaging/stage/bin`. To stage binaries built some other way: `./stage.sh <folder holding both binaries>`.

## 1. Flatpak

Needs `org.gnome.Platform//51` installed.

    flatpak/build.sh
    flatpak install --user -y dist/io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak
    flatpak run io.github.dsd_toolbox.dsdbox
    flatpak run --command=dsdbox io.github.dsd_toolbox.dsdbox --version

`flatpak/io.github.dsd_toolbox.dsdbox.yml` is the same layout as a flatpak-builder manifest (not built here).
Files are opened through the portal; the app also gets `xdg-music` for its default output folder.

## 2. Linux tarball and curl installer

    tarball.sh x86_64-linux

writes `dist/dsdbox-0.1.0-beta.1-x86_64-linux.tar.gz` and appends to `dist/SHA256SUMS`. Upload both, plus `install.sh`,
to the GitHub release of dsd-toolbox/dsdbox. Users then run:

    curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh
    curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh -s -- --system
    curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh -s -- --uninstall

The default installs to `~/.local`; `--system` installs to `/usr/local` with sudo. The installer says what it will do, verifies
the tarball against `SHA256SUMS` and installs nothing on a mismatch. `test-install.sh ../target/release` packs a build and
tests the installer with it (install, start, one measurement, uninstall, every refusal); CI runs it on every pull request with
a stand-in for the desktop app. By hand, against a local server:

    cd dist && python3 -m http.server 8765 --bind 127.0.0.1
    DSDTB_BASE_URL=http://127.0.0.1:8765 ./install.sh

Check the scripts with `shellcheck install.sh test-install.sh stage.sh tarball.sh rpm/build.sh deb/build.sh flatpak/build.sh`.

## 3. RPM (Fedora 45)

    rpm/build.sh

Builds in a fedora:45 container (3 CPUs, 6 GB) and writes `dist/rpm/dsdbox-0.1.0~beta.1-1.fc45.x86_64.rpm` and
`dist/rpm/dsdbox-cli-0.1.0~beta.1-1.fc45.x86_64.rpm`. Install test:

    podman run --rm -v packaging/dist/rpm:/r:Z registry.fedoraproject.org/fedora:45 sh -c 'dnf -y install /r/*.rpm && dsdbox --version'

## 4. DEB (Debian 13, Ubuntu 24.04)

    deb/build.sh

Builds with dpkg-deb in a debian:13 container and writes `dist/deb/dsdbox_0.1.0~beta.1-1_amd64.deb` and
`dist/deb/dsdbox-cli_0.1.0~beta.1-1_amd64.deb`. Install test. The `.deb` is copied into the container before `apt install` because apt cannot read the mount:

    podman run --rm -v packaging/dist/deb:/d:Z docker.io/library/ubuntu:24.04 sh -c 'mkdir /tmp/i && cp /d/*.deb /tmp/i && chmod -R a+rX /tmp/i && apt-get update -qq && apt-get install -y /tmp/i/*.deb && dsdbox --version'

## 5. macOS and Windows (unsigned)

`tauri.bundle.conf.json` overlays the app's `tauri.conf.json` and selects the app bundle, dmg and NSIS installers
(NSIS only on Windows: WiX msi rejects the `-beta.1` suffix). It also sets the identifier to
`io.github.dsd-toolbox.dsdbox`, with a hyphen: the Tauri bundler refuses the underscore of the Linux app id.
One script per OS builds both apps, runs the smoke test (`dsdbox --version`, `--dump` on `testdata/test-stereo-dsd64-1khz.dsf`), runs `cargo test -p dsdbox-core --release`
(real conversions) and packages into `out/`:

- Windows: `ci/windows.ps1` (Windows PowerShell; needs rustup and the MSVC Build Tools; fetches its own CMake). Writes
  `dsdbox-0.1.0-beta.1-x86_64-windows-unsigned-setup.exe` (NSIS), `dsdbox-0.1.0-beta.1-x86_64-windows-unsigned.zip`
  (both binaries, LICENSE and the third-party notices) and `SHA256SUMS`.
- macOS: `ci/mac.sh` (needs the Xcode command line tools and CMake; installs rustup when missing). Not yet run on a Mac. Writes
  `dsdbox-0.1.0-beta.1-aarch64-macos-unsigned.dmg`, `...-unsigned-app.zip` and `SHA256SUMS`.

Unsigned files carry `-unsigned` in the name, which the files of `github/release.yml` do not. Check them against
`SHA256SUMS` first. Windows SmartScreen shows "unknown publisher" (More info, Run anyway). On macOS Gatekeeper blocks
the first start: right-click the app, Open (or `xattr -dr com.apple.quarantine "dsdbox.app"`). Signing comes later:
Windows with the Certum token, macOS with the Developer ID plus notarisation.

The project's own CI builds Windows only, from `.forgejo/workflows/desktop.yml` (workflow_dispatch, tags `v*`, and pull
requests that change the Windows packaging). It has no macOS job yet. `ci/mac-run.sh` is
ready for one: it runs `ci/mac.sh` in a throw-away Mac VM when the caller sets `MAC_TRY_SSH`; `ci/mac-run-test.sh` tests
it without a Mac. `github/release.yml` builds the released installers on GitHub hosted runners, macOS included, with its own steps
(no scripts from `ci/`). Install and lint it:

    mkdir -p ../.github/workflows && cp github/release.yml ../.github/workflows/release.yml
    podman run --rm -v ..:/w:Z -w /w docker.io/rhysd/actionlint:latest

Both scripts take the versions of Rust, `tauri-cli` and (Windows) CMake from `ci/tools.env` (exact versions; change them there). The CI job
builds in a new, empty folder each time, but on one shared machine and account, so prefer the GitHub
hosted runners for files that users install.

By hand on a Mac or Windows machine, from the repository root: `sh packaging/ci/mac.sh`, or
`powershell -File packaging\ci\windows.ps1`.

`github/release.yml` also builds the Linux packages on GitHub's runner, creates the release, signs and publishes the apt
repository (`apt-repo.sh`, key fingerprint in `apt-signing-key.fpr`, secret `APT_SIGNING_KEY` of the environment `release`)
and COPR builds the release from source (`rpm/dsdbox-src.spec`, vendored crates, offline) through `.copr/Makefile` and `rpm/make-srpm.sh`.
`.copr/Makefile` stops unless the tag `v` + `VERSION` points at the checked-out commit; `rpm/make-srpm.sh REF OUTDIR` takes any
commit, for a dry run. User commands: `docs/install.md`.

## Size budget

`size-budget.json` records the size of each artifact; `check-size-budget.sh KEY FILE` fails when the file is more than 10% larger.
CI checks the terminal binary on every PR. After a packaging build run it for the others:

    ./check-size-budget.sh desktop_linux_binary stage/bin/dsdbox-gui
    ./check-size-budget.sh flatpak_bundle dist/io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak

To accept growth, change the recorded `bytes` in the same PR and give the new one-line `reason`.
