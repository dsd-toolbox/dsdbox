# Convert DSD files to PCM

The Convert page turns DSF and DFF files (DSD64) into WAV, FLAC, Ogg FLAC, AIFF or ALAC files.

1. Drop files on the page, or press **Add files…**. On Linux you can also open a DSF or DFF file with dsdbox from the file
   manager (**Open With**).
2. Pick a **Preset**. The line under the list says what it is for. If unsure, take `FLAC 24-bit / 88.2 kHz`.
3. Look at **Save to**. **Change…** picks another folder.
4. Press **Start**.

| Format | Bits | Size | Title, artist, album | Cover |
|---|---|---|---|---|
| WAV | 16 or 24 | largest | no | no |
| AIFF | 16 or 24 | as WAV | no | no |
| FLAC | 16 or 24 | smaller | yes | yes |
| Ogg FLAC (oga) | 16 or 24 | as FLAC | yes | yes |
| ALAC (m4a) | 16 | smaller | yes | no |

Titles and covers come from the tag of a DSF file. 16-bit output is dithered. An AIFF file cannot be larger than 4 GB.

## Space and time

Before the start, the page says how long the audio is, how much disk space the files need at most, and how much is
free. The time is estimated from the last file converted with the same preset, so it appears after the first one.

The free space is checked again before each file. If it is too small, that file fails with a message, and the next
one is tried. Free some space or choose another folder with **Change…**, then press **Retry**.

## While it runs

One job runs at a time, across all pages. **Cancel** stops the list and removes the unfinished file. **Retry** runs
failed and cancelled files again. A file that is already in the folder is never overwritten without asking.
If another program puts a file of that name there while the job runs, the job fails and that file stays.
Two files with the same name from different folders both get an output: the second one is `name (2)`.
The desktop app and the terminal app remember which file belongs to which input for as long as the run is on
the Results page.

## Measure the result

**Measure this result** on a finished file opens the Measure page with a quick check: peak, RMS and dynamic range.
The full check and the spectrum read a DSD bitstream, so they do not apply to PCM files.
