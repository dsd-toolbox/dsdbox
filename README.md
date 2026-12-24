# dsdbox

A desktop and terminal app for DSD audio, written in Rust. One shared engine (`crates/core`) does the work; two
shells sit on top of it: a Tauri desktop app (`apps/tauri`, the `dsdbox-gui` binary) and the `dsdbox` command (`apps/tui`):
a terminal UI with no arguments, and the subcommands `copy`, `convert`, `upsample`, `measure`, `converters`, `info` and `settings` for scripts.

## What it does (0.1.0-beta.1)

| Page | Status |
|---|---|
| Convert | DSD64 (DSF, DFF) to WAV, FLAC, Ogg FLAC, AIFF or ALAC at 88.2, 176.4 or 352.8 kHz (`dsd2pcm`); guide: `docs/convert.md` |
| Upsample | DSD or PCM to DSD64 (PCM input only), DSD128, DSD256 and up (`dsd-upsample`) |
| Copy a disc | List and extract tracks of an SACD ISO to DSF or DFF (`scarletbook`) |
| Results | Every finished job, kept until you remove it: name it, run it again, open its folder; guide: `docs/results.md` |
| Measure | Quick check of a DSD or PCM file: levels and dynamic range, for DSD also the spectrum (`audioproof`). Measuring a converter comes in a later beta |
| Library (desktop app) | Finds your installed `sacdfs` and says whether it is new enough, or how to install it. Mounting comes in a later beta; guide: `docs/library.md` |

This is a beta. Windows and macOS builds are described in `packaging/README.md`.

## Install

Every channel, with its commands: [docs/install.md](docs/install.md).

    sudo dnf copr enable aclater/dsdbox && sudo dnf install dsdbox
    flatpak install --user -y ./io.github.dsd_toolbox.dsdbox-0.1.0-beta.1.flatpak
    curl -fsSL https://github.com/dsd-toolbox/dsdbox/releases/download/v0.1.0-beta.1/install.sh | sh

Fedora (COPR), Debian and Ubuntu (apt repository and `.deb`), Flatpak, a Linux archive with `install.sh`, a Windows
installer and a macOS disk image. The Windows and macOS installers are unsigned in this beta.

## Command line

    dsdbox                       # terminal app
    dsdbox disc.iso              # terminal app on Copy a disc
    dsdbox copy disc.iso --out ~/Music/dsdbox
    dsdbox info disc.iso --json
    dsdbox isrc-submit --dry-run disc.iso          # what would go to MusicBrainz
    dsdbox convert a.dsf --to flac --bits 24      # or --to oga for Ogg FLAC
    dsdbox upsample a.dsf --rate 256
    dsdbox measure a.dsf
    dsdbox converters             # which DSD converters are installed (guide: docs/converters.md)
    dsdbox settings path

Settings are in `~/.config/dsdbox/settings.toml`; the default output folder is `~/Music/dsdbox` (an existing
`~/Music/DSD Toolbox` from the app's earlier name is kept in use). `dsdbox --help` and `man dsdbox` list every option.

## Build

    cargo build --release -p dsdbox
    cargo test --workspace --release --exclude dsdbox-gui

The desktop app also needs the webkit2gtk-4.1 and gtk3 development packages; `apps/tauri/NOTES.md` has the
container build and the Flatpak. Packages (Flatpak, RPM, DEB, tarball) are built from `packaging/`.

`crates/core/API.md` describes the engine's API for anyone writing another shell. `crates/app` is the app model the shells
are moving to (state, intents, effects and texts of a page; the Copy a disc page, which both apps draw from it, and the desktop app's Library page so far).
Test files and their origin: `testdata/README.md`.

## Licence

GPL-3.0-or-later (see `LICENSE`). The libraries it links (`dsd2pcm`, `dsd-upsample`, `scarletbook`) are
MIT OR Apache-2.0.
