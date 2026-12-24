# Install dsdbox

dsdbox 0.1.0-beta.1 is a beta. Every file below comes from the
[release page](https://github.com/dsd-toolbox/dsdbox/releases/tag/v0.1.0-beta.1), with its checksum in `SHA256SUMS`
and a build provenance attestation. The Windows and macOS installers are not signed yet; the steps below say what to expect.

Check a download before you install it (Linux and macOS), in the folder that holds the file and `SHA256SUMS`:

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

On macOS use `shasum -a 256 -c SHA256SUMS 2>/dev/null | grep OK`.

## Fedora: COPR (updates through dnf)

The COPR packages are built from the release's source on each tag, so every release arrives through `dnf` without a separate step.

- Graphical app and command line (`dsdbox`, which pulls in `dsdbox-cli`): Fedora 44, 45 and rawhide, and openSUSE Tumbleweed, on x86_64.
- Command line and terminal app only (`dsdbox-cli`; on these systems `dsdbox` is an empty package that pulls it in): RHEL 9 and 10 and CentOS Stream 9 and 10 (so also Alma and Rocky). Their repositories have no
  WebKitGTK 4.1, which the graphical app needs (RHEL 9 and Stream 9 have 4.0 only, RHEL 10 and Stream 10 have none). For the
  graphical app there, use the Flatpak.

```sh
sudo dnf copr enable aclater/dsdbox
sudo dnf install dsdbox
```

`dsdbox` is the desktop app and pulls in `dsdbox-cli`, the `dsdbox` command. For the command alone, install `dsdbox-cli`.
Start the desktop app from the application menu (or with `dsdbox-gui`), the terminal app with `dsdbox`.

## Fedora and RHEL: the .rpm file

```sh
curl -fsSLO https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/dsdbox-0.1.0.beta.1-1.fc45.x86_64.rpm
curl -fsSLO https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/dsdbox-cli-0.1.0.beta.1-1.fc45.x86_64.rpm
sudo dnf install ./dsdbox-0.1.0.beta.1-1.fc45.x86_64.rpm ./dsdbox-cli-0.1.0.beta.1-1.fc45.x86_64.rpm
```

## Debian and Ubuntu: apt repository (updates through apt)

Debian 13 and Ubuntu 24.04, amd64. The repository is signed; the signing key's fingerprint is
`0308 A97B E189 3069 1CF1 9B49 FCC5 6ACC 3142 0D37`. Check it after step 1 with
`gpg --show-keys --with-fingerprint /etc/apt/keyrings/dsdbox-archive-keyring.asc`.

1. Fetch the key and the source file:

   ```sh
   sudo install -d -m 0755 /etc/apt/keyrings
   sudo curl -fsSL -o /etc/apt/keyrings/dsdbox-archive-keyring.asc https://dsd-toolbox.github.io/dsdbox/dsdbox-archive-keyring.asc
   sudo curl -fsSL -o /etc/apt/sources.list.d/dsdbox.sources https://dsd-toolbox.github.io/dsdbox/dsdbox.sources
   ```

2. Install:

   ```sh
   sudo apt update
   sudo apt install dsdbox
   ```

The repository has one suite, `stable`, and carries the betas: apt sorts 0.1.0~beta.1 below 0.1.0, so a beta upgrades to the final release.

## Debian and Ubuntu: the .deb file

```sh
curl -fsSLO https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/dsdbox_0.1.0.beta.1-1_amd64.deb
curl -fsSLO https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/dsdbox-cli_0.1.0.beta.1-1_amd64.deb
sudo apt install ./dsdbox_0.1.0.beta.1-1_amd64.deb ./dsdbox-cli_0.1.0.beta.1-1_amd64.deb
```

## Flatpak

Needs the GNOME 51 runtime (`flatpak install flathub org.gnome.Platform//51`).

```sh
curl -fsSLO https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak
flatpak install --user -y ./io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak
flatpak run io.github.dsd_toolbox.dsdbox
```

The terminal app is in the same Flatpak: `flatpak run --command=dsdbox io.github.dsd_toolbox.dsdbox --version`.
Files are opened through the desktop portal (KDE and GNOME); the app also reads and writes the Music folder.

The Flatpak has no network access. Measuring, converting, upsampling and copying from an ISO file do not need it. Copying from
a PS3 stops with a message that says so, and the MusicBrainz lookup of names and cover art is left out: a copy then uses the
disc's own text. To use both, give the app network access and start it again:

```sh
flatpak override --user --share=network io.github.dsd_toolbox.dsdbox
```

`flatpak override --user --unshare=network io.github.dsd_toolbox.dsdbox` takes it back.

## Any Linux: archive and installer

Installs into `~/.local`. It prints what it will do, then checks the archive against `SHA256SUMS` and installs nothing when they
differ. The desktop app needs WebKitGTK 4.1 and GTK 3 from your distribution; the installer says so when they are missing.
On Debian 13 and Ubuntu 24.04, `sudo apt install libwebkit2gtk-4.1-0` brings both.

```sh
curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh
```

For all users (with sudo), or to remove it again:

```sh
curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh -s -- --system
curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh -s -- --uninstall
```

## Windows 10 and 11

Download `dsdbox-0.1.0-beta.1-x86_64-windows-setup.exe` from the release page and check it in PowerShell:

```powershell
Get-FileHash .\dsdbox-0.1.0-beta.1-x86_64-windows-setup.exe -Algorithm SHA256
```

The hash must equal the line for this file in `SHA256SUMS`. The installer is not signed yet, so Windows SmartScreen says
"Windows protected your PC": choose "More info", then "Run anyway". It installs for the current user only.

## macOS (Apple silicon)

Download `dsdbox-0.1.0-beta.1-aarch64-macos.dmg`, check it with `shasum -a 256 dsdbox-0.1.0-beta.1-aarch64-macos.dmg`
against `SHA256SUMS`, open it and drag dsdbox to Applications. The app is not signed or notarised yet: on the first start
Control-click the app, choose Open, then Open again. Or remove the quarantine mark once:

```sh
xattr -dr com.apple.quarantine /Applications/dsdbox.app
```

## The command line

`dsdbox` with no arguments starts the terminal app; `dsdbox FILE.iso` opens it on Copy a disc. The same program is the
scriptable command line:

```sh
dsdbox copy disc.iso --area stereo --out ~/Music/dsdbox
dsdbox copy ps3://192.0.2.20
dsdbox info disc.iso --json
dsdbox isrc-submit --dry-run disc.iso
dsdbox convert track.dsf --to flac --bits 24
dsdbox convert track.dsf --to oga --bits 24   # Ogg FLAC
dsdbox upsample track.dsf --rate 256
dsdbox measure track.dsf
dsdbox converters
dsdbox settings path
```

An argument that is neither a command nor an existing file is an error (exit status 2), and so is starting the terminal app
without a terminal, for example from a script.

`dsdbox --help` lists everything. The packages install the man pages (`man dsdbox`) and the completions for bash, zsh and fish;
the PowerShell completion is `share/dsdbox/completions/_dsdbox.ps1`.

## Build from source

```sh
cargo build --release -p dsdbox
```

builds the `dsdbox` command (terminal app and CLI), with its man pages and shell completions in `target/release/dsdbox-extras/share`. The desktop app also needs the webkit2gtk-4.1 and gtk3 development packages (`apps/tauri/NOTES.md`).
