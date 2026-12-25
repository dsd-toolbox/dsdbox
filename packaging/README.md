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
Ubuntu 22.04) is enough: dsdbox writes 16 and 24 bit only (32-bit PCM needs 1.4).

Their licence asks for its text in every binary package. `stage.sh` copies `docs/third-party-notices.md` into the stage, and
each package carries it: the tarball and `install.sh` in `share/doc/dsdbox/`, each `.deb` in `/usr/share/doc/<package>/` (and in
its `copyright` file), each `.rpm` in `/usr/share/licenses/<package>/`, the Flatpak in `share/licenses/<app id>/`, the macOS app
in `Contents/Resources/` and the Windows installer beside the program. The COPR package bundles neither library.

## 0. Build and stage the binaries

    ./build-binaries.sh

It builds both release binaries in an Ubuntu 24.04 container (the oldest glibc of the Linux targets, so one build
serves every package: Debian 13, Ubuntu 24.04, Fedora 45 and the GNOME 51 Flatpak runtime) with `build-in-ubuntu.sh` and
stages them in `packaging/stage/bin`. To stage binaries built some other way: `./stage.sh <folder holding both binaries>`.

The Flatpak, RPM and DEB install the desktop entry and the file type `application/x-sacd-image` from `data/`. The type goes by the
content of the file. GNOME and KDE read only the start of a file, so there an SACD image counts as any other ISO: the entry names
the ISO types too, and dsdbox is under Open With for every ISO. `test-mime.sh`, part of the RPM and DEB install tests, checks both.

## 1. Flatpak

Needs `org.gnome.Platform//51` installed.

    flatpak/build.sh
    flatpak install --user -y dist/io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak
    flatpak run io.github.dsd_toolbox.dsdbox
    flatpak run --command=dsdbox io.github.dsd_toolbox.dsdbox --version

`flatpak/io.github.dsd_toolbox.dsdbox.yml` is the same layout as a flatpak-builder manifest (not built here).
Files are opened through the portal; the app also gets `xdg-music` for its default output folder. The permissions are the
`finish-args` of the manifest; both build scripts read them from there (`flatpak/finish-args.sh`). There is no network
permission: `docs/install.md` tells users what that leaves out and how to allow it.

`../ci/flatpak-test.sh` builds the bundle with a debug build of both programs, installs it, and starts both in the sandbox
under a virtual screen. CI runs it on pull requests that change the packaging, the desktop shell or that script.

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
a stand-in for the desktop app. `test-clean-install.sh DIR` takes the finished archive and its `SHA256SUMS` to a clean Debian 13 or
Ubuntu 24.04 container, installs for all users, measures a file, starts the real desktop app and uninstalls; the CI of the `.deb`
files (section 4) runs it. By hand, against a local server:

    cd dist && python3 -m http.server 8765 --bind 127.0.0.1
    DSDTB_BASE_URL=http://127.0.0.1:8765 ./install.sh

Check the scripts with `shellcheck install.sh test-*.sh stage.sh tarball.sh build-*.sh rpm/build.sh deb/*.sh flatpak/build.sh`.

## 3. RPM (Fedora 45)

    rpm/build.sh

Runs `rpm/package.sh` (rpmbuild) in a fedora:45 container and writes `dist/rpm/dsdbox-0.1.0~beta.1-1.fc45.x86_64.rpm` and
`dist/rpm/dsdbox-cli-0.1.0~beta.1-1.fc45.x86_64.rpm`. Install test, in a clean container because it installs and removes packages:

    podman run --rm -v ..:/src:ro,z registry.fedoraproject.org/fedora:45 /src/packaging/rpm/test-rpm.sh /src/packaging/dist/rpm

It installs `dsdbox-cli`, measures a file up to the report, installs `dsdbox`, starts it on a virtual screen until its page is
drawn, and removes both. CI (`.forgejo/workflows/rpm.yml`) builds both files and runs this test on Fedora 45, and builds and
tests the source package (`rpm/make-srpm.sh`) on CentOS Stream 9 and 10, where `dsdbox` holds no program: on a pull request that
changes the packaging, every week, and by hand. Check the scripts with
`shellcheck rpm/*.sh`.

## 4. DEB (Debian 13, Ubuntu 24.04)

    deb/build.sh

Runs `deb/make-debs.sh` (dpkg-deb) in a debian:13 container and writes `dist/deb/dsdbox_0.1.0~beta.1-1_amd64.deb` and
`dist/deb/dsdbox-cli_0.1.0~beta.1-1_amd64.deb`. Install test, in a clean container because it installs and removes packages:

    podman run --rm -v ..:/src:ro,z docker.io/library/ubuntu:24.04 /src/packaging/deb/test-install.sh /src/packaging/dist/deb

It installs `dsdbox-cli`, measures a file up to the report, installs `dsdbox`, starts it on a virtual screen until its page is
drawn, and removes both. CI (`.forgejo/workflows/deb.yml`) builds both files and runs this test on Debian 13 and Ubuntu 24.04:
on a pull request that changes the packaging, every week, and by hand. It also runs `lintian` on both; an error of lintian fails it.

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
