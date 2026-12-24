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

## Add another converter

For a converter that is not in the list, or is in an unusual folder:

1. On the Measure page, under **Converters you added**, choose how the program is started: like FFmpeg, like SoX, or with
   the input and output file in one of three usual orders. You cannot type a command.
2. Press **Choose a program…** and pick the program itself (on Windows an `.exe` file).
3. Read the warning, then press **Allow and check**. dsdbox lets the program convert a tiny DSF file it makes itself and
   says whether that worked. The program runs with your rights: allow only programs you trust.

dsdbox stores the size and the SHA-256 hash of the program you allowed and compares them before each run. After an update
the list says **This program has changed since you allowed it**, and the program does not start until you allow it again.
The comparison covers the program file, not the libraries it loads.

**Remove** takes a program off the list and leaves the program itself alone. The list is in `added-converters.json`,
beside `settings.toml` (`dsdbox settings path` shows where); only your user can read it. The Flatpak cannot start other programs, so
nothing can be added there. `dsdbox converters` in a terminal does not show added programs.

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
