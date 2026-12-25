# The Library page: your disc images as folders of tracks

[sacdfs](https://github.com/dsd-toolbox/sacdfs) shows a folder of SACD images (`.iso`) as folders of DSF and WAV tracks
that any player can open. It is a separate free program; dsdbox does not contain it. The Library page of the desktop app
finds the sacdfs you have installed, has a form for what it shows, mounts and unmounts it, and can mount it at login.

The page says one of these:

- **sacdfs … is installed**, with the folder it is in.
- **sacdfs … is too old.** The page needs sacdfs 0.12.0 or later.
- **sacdfs is not installed**, or it is in an unusual folder.
- **sacdfs does not answer**: it was found, but did not tell its version. The first start of a new program can be slow;
  press **Check again**.

When sacdfs is missing or too old, the page lists the ways to install it, each with a **Copy** button. dsdbox runs none of
them itself. Press **Check again** afterwards.

## The form

With a sacdfs that is new enough, the page has these fields. dsdbox checks them as you fill them in; they are not saved yet.

| Field | Option of sacdfs | Values |
|---|---|---|
| Folder with the disc images | `SOURCE` | The whole path of a folder |
| Folder where the tracks appear; on Windows a drive letter | `MOUNTPOINT` | An empty folder, not the one with the images or a folder above it; on Windows a free letter with its colon, `S:` |
| Show the tracks as | `--format` | DSF and WAV, DSF, WAV |
| WAV sample rate | `--pcm-rate` | 88.2, 176.4, 352.8 kHz |
| WAV filter | `--pcm-filter` | Precise, fast |
| WAV low-pass | `--pcm-cutoff` | 30 kHz, 40 kHz, wide (not with 88.2 kHz) |
| WAV gain (dB) | `--pcm-gain` | -60 to 24 |
| Also show the stereo tracks upsampled to | `--upsample` | DSD128, DSD256, DSD512 |

The WAV fields are off while only DSF is shown. On Linux the page asks your sacdfs for its options (`sacdfs --help-json`), so
the defaults are its own, and an option it does not have is left out. On macOS and Windows sacdfs cannot tell them yet; the page
shows those of sacdfs 0.12. What each option does: [sacdfs options](https://github.com/dsd-toolbox/sacdfs/blob/main/docs/options.md).

## Mount and unmount

**Mount** starts sacdfs with the settings of the form. The page then shows:

- **Starting sacdfs…**: it reads the disc images first, which can take minutes for a large folder. **Cancel** gives up.
- **Mounted**: the tracks are in the folder, or on the drive, that you chose. The form cannot be changed until you unmount.
- **sacdfs could not mount the folder**, or **has stopped by itself**: the reason is in the last lines of its log.

**Unmount** asks sacdfs to stop. While a player still has a file open, sacdfs waits up to 10 seconds; after 15 seconds dsdbox ends
it by force and removes the mount. The log on the page has the last 200 lines that sacdfs wrote; dsdbox does not save them.

Quitting dsdbox unmounts too. If dsdbox itself is ended by force, sacdfs can go on without it. Unmount it by hand then:
`fusermount3 -u FOLDER` on Linux, `umount FOLDER` on macOS; on Windows end `sacdfs-win.exe` in the Task Manager.

## Mount at login

Switch on **Mount at login** to have the system start sacdfs with the settings of the form each time you log in; dsdbox itself
need not run. It changes nothing before the next login. The option keeps the settings it was switched on with: after you change
the form, switch it off and on again.

| System | What dsdbox writes |
|---|---|
| Linux | `~/.config/autostart/dsdbox-library.desktop` (XDG autostart; not used without a desktop session) |
| macOS | `~/Library/LaunchAgents/io.github.dsd_toolbox.dsdbox.library.plist` |
| Windows | `%APPDATA%\dsdbox\mount-at-login.json`, and the value `dsdbox Library` in the registry key `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`, which starts `dsdbox-gui.exe` for a moment to start sacdfs without a window |

Switching the option off removes all of it, but a sacdfs that runs goes on until you log out or unmount it by hand (see above).

- The sacdfs started at login runs apart from dsdbox: the page does not show or unmount it. While it runs, do not press
  **Mount** for the same folder or drive.
- The entry has the path of sacdfs, and on Windows that of dsdbox. After you move one of them, switch the option off and on again.
- Switch it off before you remove dsdbox.
- If the tracks are not there after a login, press **Mount**: the log on the page says why.
- The system's own list of startup programs can also turn it off. On macOS and Windows the page then still shows it as on.

## What sacdfs needs from the system

| System | Needs | If it is missing |
|---|---|---|
| Linux | FUSE: the package `fuse3` and `/dev/fuse` | Install `fuse3`; if `/dev/fuse` is still missing, `sudo modprobe fuse` |
| Windows | [WinFsp](https://winfsp.dev) 2.1 or later | `winget install WinFsp.WinFsp`; the setup program of sacdfs installs it too |
| macOS | Nothing: the Mac's own NFS client mounts the folder | |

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
