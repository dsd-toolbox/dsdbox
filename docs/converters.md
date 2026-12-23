# Find the converters on your computer

dsdbox converts with its own engine and needs no other program. The Measure page also lists the DSD converters it finds
on your computer: FFmpeg, SoX, SoX_ng and dsd2pcm. Measuring them comes in a later beta. In a terminal, `dsdbox converters`
prints the same list (`--json` for scripts).

For each converter you see:

- **Version** and the folder it is in.
- **reads DSF**, or **This build cannot read DSF files**. dsdbox lets the converter read a tiny DSF file it makes itself.
  Many builds of SoX and some of FFmpeg have no DSF support.
- **Not found**, when it is not installed or is in an unusual folder. Install it as below, then press **Check again**.

"It did not finish the DSF check in time" can happen at the first start of a program; press **Check again**.

## Where dsdbox looks

| System | Folders, in this order |
|---|---|
| macOS | Homebrew, MacPorts, `~/.cargo/bin`, then `PATH` |
| Windows | winget, Scoop, Chocolatey, folders in Program Files that start with the program's name, then `PATH` |
| Linux | `PATH` |

On Windows only `.exe` files count. The Flatpak runs in a sandbox and does not see the programs of the system; use
another [package](install.md) to find them.

## Install a converter on macOS

```sh
brew install ffmpeg          # Homebrew
sudo port install ffmpeg     # or MacPorts
brew install sox_ng          # SoX_ng, a newer SoX
```

## Install a converter on Windows

One of these, in a terminal:

```powershell
winget install --id Gyan.FFmpeg
scoop install ffmpeg
choco install ffmpeg
```

## Install a converter on Linux

Debian and Ubuntu:

```sh
sudo apt install ffmpeg
```

On other systems, install FFmpeg from your distribution. If the list then says that it cannot read DSF files, the
distribution built it without the DSD decoders.

## dsd2pcm on any system

With Rust installed:

```sh
cargo install dsd2pcm-cli
```

Ready-made programs are on the [release page](https://github.com/dsd-toolbox/dsd2pcm-rs/releases). Put `dsd2pcm` in a
folder of your `PATH`.
