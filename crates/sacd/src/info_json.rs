//! The `dsdbox info --json` document: schema version 1.
//!
//! This is a public contract (see `docs/info-json.md` and `docs/info-json.schema.json`). Any change to
//! the shape of the document, an added field included, needs a new schema number; a number is never reused.

use crate::error::Result;
use crate::source::{open_disc, Image};
use scarletbook::toc::{Area, Genre, Locale, MasterToc, Timecode, Toc, Version};
use scarletbook::Slot;
use serde::Serialize;
use std::collections::BTreeMap;

/// The number written to the `schema` member.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct VersionDoc {
    pub major: u8,
    pub minor: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct TimecodeDoc {
    pub minutes: u32,
    pub seconds: u32,
    pub frames: u32,
    /// `(minutes * 60 + seconds) * 75 + frames`.
    pub total_frames: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct GenreDoc {
    pub category: u8,
    pub index: u8,
    /// The name in the general genre table (category 1), else null.
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct LocaleDoc {
    pub language: String,
    pub charset: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TrackDoc {
    pub number: u32,
    pub start_lsn: u32,
    pub length_sectors: u32,
    pub start: TimecodeDoc,
    pub duration: TimecodeDoc,
    pub duration_seconds: f64,
    pub start_flags: u8,
    pub duration_flags: u8,
    pub isrc: Option<String>,
    pub genre: Option<GenreDoc>,
    pub text: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AreaDoc {
    /// `stereo` or `multichannel`: the master TOC slot the area came from.
    pub slot: &'static str,
    /// `TWOCHTOC` or `MULCHTOC`: the signature of the area TOC.
    pub kind: &'static str,
    pub version: VersionDoc,
    pub toc_lsn: u32,
    pub toc_sectors: u32,
    pub max_byte_rate: u32,
    pub sample_frequency_code: u8,
    pub frame_format: u8,
    /// `DST` or `DSD`.
    pub coding: &'static str,
    pub channel_count: u8,
    /// `Stereo`, `5.0`, `5.1` or `Nch`.
    pub layout: String,
    pub area_config: u8,
    pub max_available_channels: u8,
    pub area_mute_flags: u8,
    pub track_attribute: u8,
    pub playtime: TimecodeDoc,
    pub track_offset: u8,
    pub audio_start_lsn: u32,
    pub audio_end_lsn: u32,
    pub locales: Vec<LocaleDoc>,
    pub text: BTreeMap<String, String>,
    pub tracks: Vec<TrackDoc>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DateDoc {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DiscDoc {
    pub version: VersionDoc,
    pub sectors: u64,
    pub album_set_size: u16,
    pub album_sequence_number: u16,
    pub album_catalog_number: String,
    pub album_genres: Vec<GenreDoc>,
    pub disc_catalog_number: String,
    pub disc_genres: Vec<GenreDoc>,
    /// The album catalogue number as a barcode (12 to 14 digits), else null.
    pub barcode: Option<String>,
    pub hybrid: bool,
    pub date: DateDoc,
    pub locales: Vec<LocaleDoc>,
    pub text: BTreeMap<String, String>,
    /// The manufacturer information bytes as lowercase hexadecimal, or null when the disc has none.
    pub manufacturer_info: Option<String>,
    pub areas: Vec<AreaDoc>,
    /// Informative messages from reading the disc; the wording is not part of the contract.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct InfoDocument {
    pub schema: u32,
    /// The image path or `ps3://` address that was read.
    pub path: String,
    pub disc: DiscDoc,
}

fn version(v: Version) -> VersionDoc {
    VersionDoc {
        major: v.major,
        minor: v.minor,
    }
}

fn timecode(t: Timecode) -> TimecodeDoc {
    TimecodeDoc {
        minutes: u32::from(t.minutes),
        seconds: u32::from(t.seconds),
        frames: u32::from(t.frames),
        total_frames: t.frame_number(),
    }
}

/// A timecode made from a frame count (75 frames a second).
fn timecode_of_frames(n: u32) -> TimecodeDoc {
    TimecodeDoc {
        minutes: n / 4500,
        seconds: n / 75 % 60,
        frames: n % 75,
        total_frames: n,
    }
}

fn genre(g: Genre) -> GenreDoc {
    GenreDoc {
        category: g.category,
        index: g.index,
        name: g.name().map(str::to_owned),
    }
}

fn locales(l: &[Locale]) -> Vec<LocaleDoc> {
    l.iter()
        .map(|l| LocaleDoc {
            language: l.language.clone(),
            charset: l.charset,
        })
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn area(a: &Area) -> AreaDoc {
    AreaDoc {
        slot: if a.slot == Slot::TwoChannel { "stereo" } else { "multichannel" },
        kind: a.kind.signature(),
        version: version(a.version),
        toc_lsn: a.toc_lsn,
        toc_sectors: u32::from(a.toc_sectors),
        max_byte_rate: a.max_byte_rate,
        sample_frequency_code: a.sample_frequency_code,
        frame_format: a.frame_format,
        coding: if a.frame_format & 0x0f == 0 { "DST" } else { "DSD" },
        channel_count: a.channel_count,
        layout: crate::naming::layout_name(a),
        area_config: a.area_config,
        max_available_channels: a.max_available_channels,
        area_mute_flags: a.area_mute_flags,
        track_attribute: a.track_attribute,
        playtime: timecode(a.playtime),
        track_offset: a.track_offset,
        audio_start_lsn: a.audio_start_lsn,
        audio_end_lsn: a.audio_end_lsn,
        locales: locales(&a.locales),
        text: a.text.iter().map(|(i, s)| (i.name().to_owned(), s.to_owned())).collect(),
        tracks: a
            .tracks
            .iter()
            .map(|t| TrackDoc {
                number: u32::from(t.number),
                start_lsn: t.start_lsn,
                length_sectors: t.length_sectors,
                start: timecode_of_frames(t.start_frame),
                duration: timecode_of_frames(t.duration_frames),
                duration_seconds: f64::from(t.duration_frames) / 75.0,
                start_flags: t.start_flags,
                duration_flags: t.duration_flags,
                isrc: t.isrc.clone(),
                genre: t.genre.map(genre),
                text: t.text.iter().map(|(i, s)| (i.name().to_owned(), s.to_owned())).collect(),
            })
            .collect(),
    }
}

fn disc(toc: &Toc, warnings: Vec<String>) -> DiscDoc {
    let m: &MasterToc = &toc.master;
    DiscDoc {
        version: version(m.version),
        sectors: toc.sectors,
        album_set_size: m.album_set_size,
        album_sequence_number: m.album_sequence_number,
        album_catalog_number: m.album_catalog_number.clone(),
        album_genres: m.album_genres.iter().copied().map(genre).collect(),
        disc_catalog_number: m.disc_catalog_number.clone(),
        disc_genres: m.disc_genres.iter().copied().map(genre).collect(),
        barcode: crate::tags::barcode_of(toc),
        hybrid: m.hybrid(),
        date: DateDoc {
            year: m.date.year,
            month: m.date.month,
            day: m.date.day,
        },
        locales: locales(&m.locales),
        text: m.text.iter().map(|(i, s)| (i.name().to_owned(), s.to_owned())).collect(),
        manufacturer_info: m.manufacturer.as_deref().map(hex),
        areas: toc.areas.iter().map(area).collect(),
        warnings,
    }
}

/// The schema-1 document for a TOC.
pub fn document(path: &str, toc: &Toc, warnings: Vec<String>) -> InfoDocument {
    InfoDocument {
        schema: SCHEMA_VERSION,
        path: path.to_owned(),
        disc: disc(toc, warnings),
    }
}

/// Reads the TOC of an image and returns its schema-1 document.
pub fn read_document(path: &str, image: &Image) -> Result<InfoDocument> {
    let d = open_disc(image)?;
    let warnings = d.warnings().iter().map(|w| format!("{w:?}")).collect();
    Ok(document(path, d.toc(), warnings))
}
