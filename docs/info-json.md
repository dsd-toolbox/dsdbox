# dsdbox info --json (schema 1)

`dsdbox info --json PATH` prints the contents of an SACD image as JSON. It is the one contract for scripts, tag
editors and other tools that need to know what is on a disc. The machine-readable definition is
[info-json.schema.json](info-json.schema.json) (JSON Schema, draft 2020-12).

The form of the output depends on how many images were given, not on how many could be read. One image given: its
document (a JSON object); if it cannot be read, nothing is printed on standard output. Several images given: a JSON
array of the documents of the images that could be read, in the order given (an empty array `[]` when none could).
An image that cannot be read prints its error on standard error, is left out, and makes the exit status 1. `path` in
each document is the argument as given (for a PS3, `ps3://HOST` stays `ps3://HOST`, although it is opened as
`HOST:2002`). With `--json` the plain text
listing is not printed.

## Versioning

The member `schema` is the schema number, here `1`. Any change to the shape of the document needs a new number: a
field added, removed, renamed, retyped or given a different unit or meaning. A number is never reused, and a released
number is never changed afterwards. The schema file for number 1 allows no members that are not listed here, so a
document with an unknown member is not schema 1. Readers should check `schema` first and refuse a number they do not
know.

All SACD reading is done by scarletbook; this document only reports what it decoded. Text the disc stores may contain
control characters. In the output of `dsdbox info --json` every control character, and every other invisible one such as
a bidirectional override, is written as a `\uXXXX` escape (a surrogate pair above U+FFFF), so printing the document to
a terminal is safe. The decoded value still has the character: a program that prints a value must filter it.

## Document

| Member | Type | Meaning |
|---|---|---|
| `schema` | integer | Always `1`. |
| `path` | string | The image path or `ps3://` address as given. |
| `disc` | object | The disc, below. |

### disc

| Member | Type | Meaning |
|---|---|---|
| `version` | object | Master TOC version: `major`, `minor` (integers). |
| `sectors` | integer | Logical sectors (2048 bytes) in the image. |
| `album_set_size` | integer | Discs in the album set. |
| `album_sequence_number` | integer | This disc's number in the set. |
| `album_catalog_number` | string | Album catalogue number, trimmed; may be empty. |
| `album_genres` | array of genre | The four album genre entries. |
| `disc_catalog_number` | string | Disc catalogue number, trimmed; may be empty. |
| `disc_genres` | array of genre | The four disc genre entries. |
| `barcode` | string or null | The album catalogue number with spaces removed, when it is 12 to 14 digits and not all zeros, else null. |
| `hybrid` | boolean | The disc also has a CD layer. |
| `date` | object | `year`, `month`, `day` (integers); all zero when unset. |
| `locales` | array of locale | Text languages of the disc. |
| `text` | object | Disc text: item name to string (see below). Only items the disc has are present. |
| `manufacturer_info` | string or null | The manufacturer sector bytes as lowercase hexadecimal, or null. |
| `areas` | array of area | The audio areas, in master TOC slot order. |
| `warnings` | array of string | Messages from reading the disc. The wording is informative only. |

Disc text items: `album_title`, `album_artist`, `album_publisher`, `album_copyright`, `disc_title`, `disc_artist`,
`disc_publisher`, `disc_copyright`, and the same eight with the suffix `_phonetic`.

### area

| Member | Type | Meaning |
|---|---|---|
| `slot` | string | `stereo` or `multichannel`: the master TOC slot. |
| `kind` | string | `TWOCHTOC` or `MULCHTOC`: the area TOC signature. |
| `version` | object | Area TOC version (`major`, `minor`). |
| `toc_lsn` | integer | Sector (LSN) of the TOC copy that was used. |
| `toc_sectors` | integer | Area TOC size in sectors. |
| `max_byte_rate` | integer | Maximum byte rate as stored. |
| `sample_frequency_code` | integer | Stored code; 4 is DSD64. |
| `frame_format` | integer | Low 4 bits of the stored frame format. |
| `coding` | string | `DST` or `DSD`. |
| `channel_count` | integer | Channels. |
| `layout` | string | `Stereo`, `5.0`, `5.1` or `<n>ch`. |
| `area_config` | integer | Stored area configuration byte (loudspeaker set-up in the low 3 bits). |
| `max_available_channels` | integer | Stored value. |
| `area_mute_flags` | integer | Stored value. |
| `track_attribute` | integer | Stored value (low 4 bits). |
| `playtime` | timecode | Total play time of the area. |
| `track_offset` | integer | Stored value. |
| `audio_start_lsn`, `audio_end_lsn` | integer | First and last (inclusive) sector of the audio. |
| `locales` | array of locale | Text languages of the area. |
| `text` | object | Area text: `description`, `copyright`, `description_phonetic`, `copyright_phonetic`. |
| `tracks` | array of track | Tracks in order, numbered from 1. |

### track

| Member | Type | Meaning |
|---|---|---|
| `number` | integer | Track number, 1-based within the area. |
| `start_lsn` | integer | Start sector as stored. |
| `length_sectors` | integer | Length in sectors as stored. |
| `start` | timecode | Start time (after clamping to the area play time). |
| `duration` | timecode | Duration (after clamping). |
| `duration_seconds` | number | `duration.total_frames / 75`. |
| `start_flags`, `duration_flags` | integer | Stored flag bytes. |
| `isrc` | string or null | ISRC with spaces trimmed; null when blank. Its syntax is not validated. |
| `genre` | genre or null | Track genre, null when the area has none. |
| `text` | object | Track text items present: `title`, `performer`, `songwriter`, `composer`, `arranger`, `message`, `extra_message` and the same seven with the suffix `_phonetic`. |

### Shared objects

- timecode: `minutes`, `seconds`, `frames` (integers; 75 frames a second; values as the disc stores them, not
  validated) and `total_frames` = `(minutes * 60 + seconds) * 75 + frames`. For a track, the three parts are derived
  from the clamped frame count.
- genre: `category` (the genre table byte), `index` (the genre index byte), `name` (string from the general table when
  `category` is 1, else null).
- locale: `language` (two-letter code, trailing spaces and NULs removed) and `charset` (stored character set code).
- text objects map item names to strings; items the disc does not store are left out, not empty.

## Mapping from pysacd

`read_toc` corresponds to `disc`; `Disc.areas` to `areas`; `Area.tracks` to `tracks`; `Timecode`, `Genre` and
`Locale` to the objects above; `Disc.text` and `Track.text` to `text`; `Area.kind`, `track_start`, `track_end`,
`total_playtime` to `kind`, `audio_start_lsn`, `audio_end_lsn`, `playtime`.

### Differences from pysacd

These are intended. `crates/sacd/scripts/compare-toc-with-pysacd.py` compares every field of pysacd's `read_toc` with
this document for the images it is given, and reports any other difference as an error.

| pysacd | This document | Reason |
|---|---|---|
| `Area.speaker_config` is `5ch` or `5.1ch` | `layout` is `5.0` or `5.1` | The names the rest of dsdbox uses. |
| `Genre.name` always has a value: the general table's name for any category, `Unknown(n)` for an unknown index | `name` is null when `category` is not 1 or the index is unknown | The table is for the general category only; `category` and `index` are always given. |
| `Track.start` and `Track.duration` keep the stored minutes, seconds and frames, even out of range (such as 255:255:255) | The parts come from the frame count | `total_frames` is the same. |
| `Disc.manufacturer_info` is empty when there is none | `manufacturer_info` is null | Null means absent in the whole document. |
| `Area.warnings` holds an area's messages | All messages are in `disc.warnings` | The wording and number of messages depend on the scarletbook version and are informative only. |
| `Track.isrc_stored`, `Locale.codec` | Not present | `read_toc` never fills the first; the second is a Python codec name that follows from `charset`. |
