# Results: the runs you keep

Every job that finishes in the desktop app or the terminal app is listed on the Results page of both: conversions, upsamplings, disc copies and
measurements, also those that failed or were cancelled. The list is still there when you start the app again.

- **Click a run** to see everything about it: the input, the outcome in words, the files and the settings it used.
- **Name it** there. The name takes the place of the file name in the list.
- **Run again** starts the same job with the same settings. If its files are still there, you are asked what to do with
  them, as for a new job. The input must still be where it was.
- **Open folder** shows the folder the files went to.
- **Show the result** opens a measurement on the Measure page again.
- **Remove from the list…** takes the run off the list. The files it made stay.

## In the terminal app

The page is number 5. The keys for the marked run:

| Key | |
|---|---|
| Enter | everything about it; Up and Down scroll |
| n | name it; an empty name takes the name away |
| r | run it again; `x` cancels |
| o | open its folder, or show where it is |
| d | remove it from the list, after a `y` |

`m` changes how many runs to keep, and `t` removes the oldest ones above that number, after a `y`. The result of a
measurement opens in the desktop app only.

The first time you start the terminal app without a file, it shows the first steps. To see them again, press `?` and then `f`.
Both apps note that you have seen them, so they come up in one of the two.

## How many are kept

**Runs to keep** is the last 50 at first; 200, 1000 and all of them are the other choices. Runs you named do not count and
are always kept.

Nothing is removed by itself. When there are more runs than you chose, the page says how many, and a button removes the
oldest ones after you confirm. Choose a higher number to keep them.

## Where the list is

In `runs.jsonl`, which only you can read:

| System | Folder |
|---|---|
| Linux | `~/.local/share/dsdbox` |
| Flatpak | `~/.var/app/io.github.dsd_toolbox.dsdbox/data/dsdbox` |
| macOS | `~/Library/Application Support/dsdbox` |
| Windows | `%LOCALAPPDATA%\dsdbox` |

It holds file names, folders and, for a copy over the network, the address of the PS3. To forget everything, quit both apps
and delete the file. The commands for scripts (`dsdbox convert` and the others) do not add to the list.

Both apps can be open at the same time: neither loses a run of the other. The empty file `runs.lock` beside the list is for
that. The desktop app shows what the terminal app has added when you open its Results page, and the other way round. The
Flatpak has a list of its own, which its terminal app shares.
