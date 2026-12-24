#!/usr/bin/env python3
"""Compares pysacd's TOC API (the oracle) with `dsdbox info --json`, field by field.

    compare-toc-with-pysacd.py [--dsdbox PROGRAM] [--schema FILE] [--expect N] ISO_OR_DIRECTORY...

Needs pysacd (`pip install --no-deps pysacd==0.6.0`) and a built dsdbox. A directory is searched for *.iso files. Images are
only read. With --schema (docs/info-json.schema.json; needs the jsonschema package) every document is also checked
against that file. Prints one row per difference, then a summary. A difference listed in docs/info-json.md ("Differences from
pysacd") is counted there with its reason; any other one is UNEXPLAINED. Exit status: 0 when every image was compared
and every difference is explained, 1 otherwise, 2 when there was nothing to compare or the number of images is not the
one given with --expect.

Every field and property of pysacd's objects must be compared here or be named in NOT_COMPARED: one this script does
not know ends it with an error.
"""

import argparse
import collections
import concurrent.futures
import dataclasses
import json
import subprocess
import sys
from pathlib import Path

import pysacd

# The intended differences, with the reason. docs/info-json.md has the same list for readers.
REASONS = {
    "speaker-names": "area.layout uses the names 5.0 and 5.1, pysacd 5ch and 5.1ch",
    "genre-name": "a genre name is given for category 1 (general) and a known index only, else null; pysacd names every "
                  "category from that table and an unknown index Unknown(n)",
    "empty-is-null": "no manufacturer information is null, pysacd an empty value",
    "warnings": "the wording and number of messages depend on the scarletbook version and are informative only; pysacd "
                "keeps an area's messages with the area, disc.warnings has all of them",
    "track-time-parts": "a track's minutes, seconds, frames come from its frame count; pysacd keeps the stored "
                        "parts. total_frames is equal",
}

NOT_COMPARED = {
    "Track.isrc_stored": "read_toc leaves it None; only pysacd's sacd_extract-compatible output fills it",
    "Locale.codec": "a Python codec name, made from charset",
}

GENERAL = 1     # the genre category that has a name table


def surface(cls):
    """The public fields and properties of one of pysacd's classes."""
    fields = {f.name for f in dataclasses.fields(cls)}
    return fields | {n for n, v in vars(cls).items() if isinstance(v, property) and not n.startswith("_")}


class Comparison:
    def __init__(self):
        self.rows = []          # (where, field, pysacd, dsdbox, reason key or None)
        self.values = 0
        self.seen = collections.defaultdict(set)

    def eq(self, cls, where, name, want, got, reason=None):
        """One value: `name` is pysacd's name for it."""
        self.seen[cls].add(name)
        self.values += 1
        if want != got or type(want) is not type(got):
            self.rows.append((where, f"{cls}.{name}", want, got, reason))

    def timecode(self, cls, where, name, want, got, derived):
        self.seen[cls].add(name)
        same_time = want.total_frames == got["total_frames"]
        for part in ("minutes", "seconds", "frames"):
            self.eq("Timecode", f"{where} {name}", part, getattr(want, part), got[part],
                    "track-time-parts" if derived and same_time else None)
        self.eq("Timecode", f"{where} {name}", "total_frames", want.total_frames, got["total_frames"])
        self.eq("Timecode", f"{where} {name}", "seconds_float", want.seconds_float, got["total_frames"] / 75)

    def genre(self, cls, where, name, want, got):
        self.seen[cls].add(name)
        self.eq(cls, where, name, want is None, got is None)
        if want is None or got is None:
            return
        at = f"{where} {name}"
        self.eq("Genre", at, "category", want.category, got["category"])
        self.eq("Genre", at, "genre", want.genre, got["index"])
        # The category's name follows from its number, which is compared above.
        self.seen["Genre"].add("category_name")
        self.eq("Genre", at, "name", want.name, got["name"],
                "genre-name" if got["name"] is None and (want.category != GENERAL or want.name.startswith("Unknown("))
                else None)

    def genres(self, cls, where, name, want, got):
        self.eq(cls, where, name, len(want), len(got))
        for i, (w, g) in enumerate(zip(want, got)):
            self.genre(cls, f"{where} [{i}]", name, w, g)

    def locales(self, cls, where, want, got):
        self.eq(cls, where, "locales", len(want), len(got))
        for i, (w, g) in enumerate(zip(want, got)):
            self.eq("Locale", f"{where} locale {i}", "language", w.language, g["language"])
            self.eq("Locale", f"{where} locale {i}", "charset", w.charset, g["charset"])

    def text(self, cls, where, want, got):
        self.seen[cls].add("text")
        for item in sorted(want.keys() | got.keys()):
            self.values += 1
            if want.get(item) != got.get(item):
                self.rows.append((where, f"{cls}.text[{item}]", want.get(item), got.get(item), None))

    def track(self, where, t, j):
        def eq(name, got, reason=None):
            self.eq("Track", where, name, getattr(t, name), got, reason)
        eq("number", j["number"])
        eq("start_lsn", j["start_lsn"])
        eq("length_lsn", j["length_sectors"])
        self.timecode("Track", where, "start", t.start, j["start"], True)
        self.timecode("Track", where, "duration", t.duration, j["duration"], True)
        self.eq("Timecode", f"{where} duration", "seconds_float", t.duration.seconds_float, j["duration_seconds"])
        eq("flags", j["duration_flags"])
        eq("start_flags", j["start_flags"])
        eq("isrc", j["isrc"])
        self.genre("Track", where, "genre", t.genre, j["genre"])
        self.text("Track", where, t.text, j["text"])
        eq("title", j["text"].get("title"))
        eq("performer", j["text"].get("performer"))

    def area(self, where, a, j):
        def eq(name, got, reason=None):
            self.eq("Area", where, name, getattr(a, name), got, reason)
        eq("kind", j["kind"])
        eq("is_stereo", j["kind"] == "TWOCHTOC")
        eq("is_multichannel", j["kind"] == "MULCHTOC")
        eq("slot", {"stereo": 0, "multichannel": 1}[j["slot"]])
        eq("version", (j["version"]["major"], j["version"]["minor"]))
        eq("toc_start", j["toc_lsn"])
        eq("toc_size", j["toc_sectors"])
        for name in ("max_byte_rate", "sample_frequency_code", "frame_format", "channel_count", "area_config",
                     "max_available_channels", "area_mute_flags", "track_attribute", "track_offset"):
            eq(name, j[name])
        eq("is_dst", j["coding"] == "DST")
        # Both follow from a number that is compared above; they have no member of their own.
        self.seen["Area"] |= {"frame_format_name", "sample_rate"}
        names = {"5.0": "5ch", "5.1": "5.1ch"}
        eq("speaker_config", j["layout"], "speaker-names" if names.get(j["layout"]) == a.speaker_config else None)
        self.timecode("Area", where, "total_playtime", a.total_playtime, j["playtime"], False)
        eq("track_start", j["audio_start_lsn"])
        eq("track_end", j["audio_end_lsn"])
        self.locales("Area", where, a.locales, j["locales"])
        for name in ("description", "copyright", "description_phonetic", "copyright_phonetic"):
            eq(name, j["text"].get(name))
        for name in sorted(j["text"].keys() - surface(pysacd.Area)):
            self.rows.append((where, f"Area.text[{name}]", None, j["text"][name], None))
        self.eq("Area", where, "tracks", len(a.tracks), len(j["tracks"]))
        for t, k in zip(a.tracks, j["tracks"]):
            self.track(f"{where} track {t.number}", t, k)

    def disc(self, d, sectors, j):
        def eq(name, got, reason=None):
            self.eq("Disc", "disc", name, getattr(d, name), got, reason)
        text = j["text"]
        eq("version", (j["version"]["major"], j["version"]["minor"]))
        for name in ("album_set_size", "album_sequence_number", "album_catalog_number", "disc_catalog_number",
                     "hybrid"):
            eq(name, j[name])
        eq("date", (j["date"]["year"], j["date"]["month"], j["date"]["day"]))
        self.genres("Disc", "disc", "album_genres", d.album_genres, j["album_genres"])
        self.genres("Disc", "disc", "disc_genres", d.disc_genres, j["disc_genres"])
        self.locales("Disc", "disc", d.locales, j["locales"])
        self.text("Disc", "disc", d.text, text)
        eq("title", text.get("disc_title") or text.get("album_title"))
        eq("artist", text.get("disc_artist") or text.get("album_artist"))
        info = j["manufacturer_info"]
        eq("manufacturer_info", None if info is None else bytes.fromhex(info),
           "empty-is-null" if info is None and d.manufacturer_info == b"" else None)
        messages = d.warnings + [w for a in d.areas for w in a.warnings]
        self.seen["Area"].add("warnings")
        self.seen["Disc"].add("warnings")
        if len(messages) != len(j["warnings"]):
            self.rows.append(("disc", "Disc.warnings", messages, j["warnings"], "warnings"))
        self.eq("SACDImage", "disc", "total_sectors", sectors, j["sectors"])
        self.eq("Disc", "disc", "areas", len(d.areas), len(j["areas"]))
        for name, kind in (("stereo", "TWOCHTOC"), ("multichannel", "MULCHTOC")):
            mine = getattr(d, name)
            self.eq("Disc", "disc", name, None if mine is None else mine.toc_start,
                    next((a["toc_lsn"] for a in j["areas"] if a["kind"] == kind), None))
        for i, (a, k) in enumerate(zip(d.areas, j["areas"])):
            self.area(f"area {i}", a, k)


def compare(iso, program, validator):
    """(Comparison, None), or (None, message) when the image could not be compared; ("both", message) when
    neither program reads it."""
    try:
        with pysacd.SACDImage(iso) as image:
            toc, sectors, error = image.read_toc(), image.total_sectors, None
    except (pysacd.SACDError, OSError) as e:
        toc, sectors, error = None, None, str(e) or type(e).__name__
    run = subprocess.run([program, "info", "--json", str(iso)], capture_output=True, timeout=300, check=False)
    if error is not None and run.returncode != 0:
        return "both", error
    if error is not None:
        return None, f"only dsdbox reads it; pysacd: {error}"
    if run.returncode != 0:
        return None, f"only pysacd reads it; dsdbox: {run.stderr.decode(errors='replace').strip()}"
    doc = json.loads(run.stdout)
    if doc["schema"] != 1:
        return None, f"schema {doc['schema']}, this script knows 1"
    c = Comparison()
    if validator is not None:
        for e in validator.iter_errors(doc):
            c.rows.append(("schema", e.json_path, "valid", e.message, None))
    c.disc(toc, sectors, doc["disc"])
    return c, None


def shown(value):
    text = ascii(value)
    return text if len(text) <= 60 else text[:57] + "..."


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    p.add_argument("--dsdbox", default="target/release/dsdbox")
    p.add_argument("--schema", type=Path, help="also check every document against this JSON Schema file")
    p.add_argument("--jobs", type=int, default=4, help="images read at the same time (default 4)")
    p.add_argument("--expect", type=int, help="the number of images there must be")
    p.add_argument("paths", nargs="+", type=Path)
    args = p.parse_args()

    images = []
    for path in args.paths:
        images += sorted(f for f in path.rglob("*") if f.suffix.lower() == ".iso" and f.is_file()) \
            if path.is_dir() else [path]
    if not images or args.expect not in (None, len(images)):
        print(f"{len(images)} images found" + (f", {args.expect} expected" if args.expect is not None else ""))
        return 2

    validator = None
    if args.schema:
        import jsonschema
        validator = jsonschema.Draft202012Validator(json.loads(args.schema.read_text(encoding="utf-8")))

    explained, seen = collections.Counter(), collections.defaultdict(set)
    explained_images = collections.defaultdict(set)
    values = compared = neither = unexplained = failed = 0
    print("image | where | field | pysacd | dsdbox | reason")
    with concurrent.futures.ThreadPoolExecutor(max(1, args.jobs)) as pool:
        results = list(pool.map(lambda iso: compare(iso, args.dsdbox, validator), images))
    for n, (iso, (c, message)) in enumerate(zip(images, results), 1):
        if c == "both":
            neither += 1
            print(f"{n} {ascii(iso.name)} | neither program reads it: {ascii(message)}")
            continue
        if c is None:
            failed += 1
            print(f"{n} {ascii(iso.name)} | NOT COMPARED: {ascii(message)}")
            continue
        compared += 1
        values += c.values
        for cls, names in c.seen.items():
            seen[cls] |= names
        for where, name, want, got, reason in c.rows:
            if reason is None:
                unexplained += 1
                print(f"{n} {ascii(iso.name)} | {where} | {name} | {shown(want)} | {shown(got)} | UNEXPLAINED")
            else:
                explained[name, reason] += 1
                explained_images[name, reason].add(n)

    print(f"\n{len(images)} images: {compared} compared, {neither} that neither program reads, {failed} not compared")
    print(f"{values} values compared, {unexplained} unexplained differences, {sum(explained.values())} explained")
    for (name, reason), count in sorted(explained.items()):
        print(f"  {name}: {count} in {len(explained_images[name, reason])} images: {REASONS[reason]}")

    # Only with tracks and genres on some image is every class reached.
    unknown = [f"{cls.__name__}.{name}"
               for cls in (pysacd.Disc, pysacd.Area, pysacd.Track, pysacd.Timecode, pysacd.Genre, pysacd.Locale)
               for name in sorted(surface(cls) - seen[cls.__name__])
               if f"{cls.__name__}.{name}" not in NOT_COMPARED]
    if unknown:
        print("pysacd fields that no image had compared: " + ", ".join(unknown))
    return 1 if unexplained or failed or unknown or not compared else 0


if __name__ == "__main__":
    sys.exit(main())
