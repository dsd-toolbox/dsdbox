# Results: the runs you keep

Every job that finishes in the desktop app is listed on the Results page: conversions, upsamplings, disc copies and
measurements, also those that failed or were cancelled. The list is still there when you start the app again.

- **Click a run** to see everything about it: the input, the outcome in words, the files and the settings it used.
- **Name it** there. The name takes the place of the file name in the list.
- **Run again** starts the same job with the same settings. If its files are still there, you are asked what to do with
  them, as for a new job. The input must still be where it was.
- **Open folder** shows the folder the files went to.
- **Show the result** opens a measurement on the Measure page again.
- **Remove from the list…** takes the run off the list. The files it made stay.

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

It holds file names, folders and, for a copy over the network, the address of the PS3. To forget everything, quit the app
and delete the file. The terminal app and the `dsdbox` command do not add to the list.
