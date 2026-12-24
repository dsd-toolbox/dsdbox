# The Library page: your disc images as folders of tracks

[sacdfs](https://github.com/dsd-toolbox/sacdfs) shows a folder of SACD images (`.iso`) as folders of DSF and WAV tracks
that any player can open. It is a separate free program; dsdbox does not contain it. The Library page of the desktop app
finds the sacdfs you have installed. Mounting from the page comes in a later beta.

The page says one of these:

- **sacdfs … is installed**, with the folder it is in.
- **sacdfs … is too old.** The page needs sacdfs 0.12.0 or later.
- **sacdfs is not installed**, or it is in an unusual folder.
- **sacdfs does not answer**: it was found, but did not tell its version. The first start of a new program can be slow;
  press **Check again**.

When sacdfs is missing or too old, the page lists the ways to install it, each with a **Copy** button. dsdbox runs none of
them itself. Press **Check again** afterwards.

## Where dsdbox looks

| System | Program | Folders, in this order |
|---|---|---|
| Linux | `sacdfs` | `PATH`, `/usr/local/bin`, `/usr/bin`, `~/.local/bin` |
| macOS | `sacdfs-nfs` | Homebrew, MacPorts, `~/.cargo/bin`, the releases unpacked in `~/sacdfs` (newest first), then `PATH` |
| Windows | `sacdfs-win.exe` | winget, Scoop, Chocolatey, folders in Program Files that start with `sacdfs`, `%LOCALAPPDATA%\Programs\sacdfs`, Program Files itself, then `PATH` |

With several copies, dsdbox takes the first that is new enough. The Flatpak runs in a sandbox and does not see the programs
of the system; use another [package](install.md) for this page.

## Install sacdfs on Windows

Download the file ending in `windows-setup.exe` from <https://github.com/dsd-toolbox/sacdfs/releases/latest> and open it. It
installs WinFsp too. The [guide](https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/windows.md) shows how to check
the download.

## Install sacdfs on macOS

Follow the [guide](https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/macos.md) up to the step that unpacks the
archive. There is no Homebrew formula yet.

## Install sacdfs on Linux

Fedora:

```sh
sudo dnf copr enable aclater/sacdfs
sudo dnf install --refresh sacdfs
```

Debian and Ubuntu:

```sh
sudo install -d -m 0755 /etc/apt/keyrings
sudo curl -fsSL -o /etc/apt/keyrings/sacdfs-archive-keyring.asc https://dsd-toolbox.github.io/sacdfs/sacdfs-archive-keyring.asc
sudo curl -fsSL -o /etc/apt/sources.list.d/sacdfs.sources https://dsd-toolbox.github.io/sacdfs/sacdfs.sources
sudo apt update
sudo apt install sacdfs
```

COPR and apt can have a new release later than the [release page](https://github.com/dsd-toolbox/sacdfs/releases/latest). If
the page still says that sacdfs is too old, install the package from there. Other systems: the
[install guide](https://github.com/dsd-toolbox/sacdfs/blob/main/docs/install/README.md).
