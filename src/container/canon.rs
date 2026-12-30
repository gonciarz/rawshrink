//! Canon CR2, which is a TIFF, and CR3, a box file with small TIFFs inside.

use std::ops::Range;

use super::{
    Container, DngTags, PreviewAt, Sensor,
    common::{self, Levels},
};
use crate::{
    Result,
    camera::Area,
    codec::{
        Codec,
        canon::Slices,
        foreign::{self, Coding},
        ljpeg,
    },
    err,
    layout::Shape,
    raw::Raw,
    tiff::{
        Ifd, Tiff,
        tags::*,
        writer::{Dir, Note, Value},
    },
};

const SLICES: u16 = 0xc640;
const MOSAIC: u16 = 0xc5e0;

/// Tags of the MakerNote
mod note {
    pub const COLOR_SPACE: u16 = 0xb4;
    pub const COLOR_DATA: u16 = 0x4001;
    pub const SENSOR: u16 = 0xe0;
}

fn adobe_rgb(t: &Tiff, note: &Ifd) -> bool {
    t.int(note, note::COLOR_SPACE).ok().flatten() == Some(2)
}

/// The part of a frame of this size that the camera shows
fn shown(t: &Tiff, note: &Ifd, raw: &Raw) -> Result<Option<Area>> {
    let sensor = t.ints(note, note::SENSOR)?.unwrap_or_default();
    let Some(&[_, width, height, _, _, left, top, right, bottom]) = sensor.first_chunk() else {
        return Ok(None);
    };
    let ordered = left <= right && top <= bottom && right < width && bottom < height;
    let same = (width as usize, height as usize) == (raw.width, raw.height);
    Ok((same && ordered).then(|| (left, top, right - left + 1, bottom - top + 1)))
}

/// White balance and black level. Where they are in Canon's color data depends on its length and first value;
/// positions as in ExifTool's documentation and flashraw.
fn levels(t: &Tiff, note: &Ifd) -> Result<Levels> {
    let Some(entry) = note.get(note::COLOR_DATA) else {
        return err("the file has no white balance that can be read");
    };
    let bytes = t.value_bytes(entry)?;
    let value = |i: usize| t.u16(entry.offset + 2 * i).map(u32::from);
    let (count, version) = (entry.count, value(0)?);
    let (gains, black) = match (count, version) {
        (582, _) => (0x19, 0xa6),
        (653, _) => (0x22, 0x11e),
        (796, _) => (0x3f, 0xc4),
        (674 | 692 | 702 | 1227 | 1250 | 1251 | 1337 | 1338 | 1346, 2 | 3) => (0x3f, 0xe7),
        (674 | 692 | 702 | 1227 | 1250 | 1251 | 1337 | 1338 | 1346, 4 | 5) => (0x3f, 0x2b4),
        (674 | 692 | 702 | 1227 | 1250 | 1251 | 1337 | 1338 | 1346, 6 | 7) => (0x3f, 0x2cb),
        (674 | 692 | 702 | 1227 | 1250 | 1251 | 1337 | 1338 | 1346, 9) => (0x3f, 0x2cf),
        (1273 | 1275, _) => (0x3f, 0x1df),
        (1312 | 1313 | 1316 | 1506, 10) => (0x3f, 0x1f8),
        (1312 | 1313 | 1316 | 1506, 11) => (0x3f, 0x2d8),
        (1353 | 1560 | 1592 | 1602, 14) => (0x3f, 0x22c),
        (1353 | 1560 | 1592 | 1602, 12 | 13 | 15) => (0x3f, 0x30a),
        (5120, 0xfffc) => (0x47, 0x14d),
        (5120, 0xfffd) => (0x47, 0x108),
        (1816 | 1820 | 1824, _) => (0x47, 0x149),
        (1770 | 2024 | 3656, _) => (0x55, 0x157),
        (3778 | 3973, 0..64) => (0x69, 0x16b),
        (3778, _) | (4528, _) => (0x69, 0x17f),
        _ => {
            return err(format!(
                "Canon's color data of kind {count}/{version} is not known"
            ));
        }
    };
    if bytes.len() < 2 * (black + 4) {
        return err("Canon's color data is cut short");
    }
    let four = |at: usize| {
        Ok::<_, crate::Error>([value(at)?, value(at + 1)?, value(at + 2)?, value(at + 3)?])
    };
    let [r, g, _, b] = four(gains)?;
    let black = four(black)?;
    if black.contains(&0) {
        return err("the file has no black level");
    }
    Ok(Levels {
        gains: [r, g, b],
        black: Some(black),
        shown: None,
    })
}

pub struct Cr2<'a> {
    tiff: Tiff<'a>,
    lists: Vec<Ifd>,
    /// Lists whose data is a lossless JPEG
    frames: Vec<usize>,
}

impl<'a> Cr2<'a> {
    pub fn new(tiff: Tiff<'a>, first: usize) -> Result<Self> {
        let lists = tiff.chain(first)?;
        let mut frames = Vec::new();
        for (i, ifd) in lists.iter().enumerate() {
            if let [part] = &tiff.blocks(ifd, STRIP_OFFSETS, STRIP_BYTE_COUNTS)?[..]
                && ljpeg::info(tiff.data.get(part.start..).unwrap_or_default()).is_some()
            {
                frames.push(i);
            }
        }
        Ok(Self {
            tiff,
            lists,
            frames,
        })
    }

    /// The MakerNote counts positions from the start of the file
    fn note(&self) -> Result<Ifd> {
        let (_, note) = common::exif_and_note(&self.tiff, &self.lists[0])?;
        self.tiff.ifd(note.start)
    }
}

impl Container for Cr2<'_> {
    fn frames(&self) -> usize {
        self.frames.len()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        let (t, ifd) = (&self.tiff, &self.lists[self.frames[frame]]);
        let part = t.blocks(ifd, STRIP_OFFSETS, STRIP_BYTE_COUNTS)?.remove(0);
        let Some(jpeg) = t.data.get(part.start..).and_then(ljpeg::info) else {
            return err("the CR2 has no sensor data");
        };
        if jpeg.subsampled || jpeg.components == 3 {
            return err(
                "small raws of Canon (sRAW, mRAW) are not supported: their colors are already mixed",
            );
        }
        let slices = match t.ints(ifd, SLICES)?.as_deref() {
            Some([n, width, last]) if *n > 0 => {
                let mut slices = vec![*width as usize; *n as usize];
                slices.push(*last as usize);
                slices
            }
            // Two rows of the sensor in one of the JPEG
            _ if jpeg.row > 4 * jpeg.height => vec![jpeg.row / 2],
            _ => vec![jpeg.row],
        };
        let (width, all) = (slices.iter().sum::<usize>(), jpeg.row * jpeg.height);
        if width == 0 || !all.is_multiple_of(width) {
            return err("the slices of the CR2 don't fit its sensor data");
        }
        let shape = Shape {
            width,
            height: all / width,
            channels: 1,
        };
        for (tag, size) in [(IMAGE_WIDTH, shape.width), (IMAGE_LENGTH, shape.height)] {
            if t.int(ifd, tag)?.is_some_and(|v| v as usize != size) {
                return err("the CR2 names two sizes for its sensor data");
            }
        }
        let cfa = match t.int(ifd, MOSAIC)? {
            Some(1) => vec![2, 2, 0, 1, 1, 2],
            Some(2) => vec![2, 2, 2, 1, 1, 0],
            Some(3) => vec![2, 2, 1, 2, 0, 1],
            Some(4) => vec![2, 2, 1, 0, 2, 1],
            _ => return err("the file doesn't say which color the pixels have"),
        };
        common::one_piece(
            t.data,
            shape,
            part,
            Codec::Canon(Slices(slices)),
            jpeg.bits,
            cfa,
        )
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let adobe = self.note().is_ok_and(|n| adobe_rgb(&self.tiff, &n));
        let lists = self.lists.iter().enumerate();
        let others = lists.filter(|(i, _)| !self.frames.contains(i));
        let others: Vec<Ifd> = others.map(|(_, ifd)| ifd.clone()).collect();
        common::previews(&self.tiff, &others, adobe)
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let note = self.note()?;
        let mut levels = levels(&self.tiff, &note)?;
        levels.shown = shown(&self.tiff, &note, raw)?;
        common::dng_tags(&self.tiff, &self.lists[0], raw, levels)
    }
}

/// One picture in the movie box, or the notes about the photo
#[derive(Default)]
struct Track {
    /// The CMP1 box, only for sensor data
    header: Option<Vec<u8>>,
    notes: bool,
    size: usize,
    at: usize,
}

#[derive(Default)]
pub struct Cr3<'a> {
    data: &'a [u8],
    tracks: Vec<Track>,
    /// Main tags, EXIF, MakerNote and GPS
    lists: [Option<&'a [u8]>; 4],
}

fn be32(d: &[u8], at: usize) -> Result<usize> {
    match d.get(at..).and_then(|d| d.first_chunk()) {
        Some(b) => Ok(u32::from_be_bytes(*b) as usize),
        None => err("a box of the CR3 is cut short"),
    }
}

/// Name and content of each box
fn boxes(data: &[u8], mut at: usize) -> Result<Vec<(&[u8], Range<usize>)>> {
    let mut found = Vec::new();
    while at + 8 <= data.len() {
        let (start, name) = (at, &data[at + 4..at + 8]);
        let (mut head, mut size) = (8, be32(data, at)?);
        if size == 1 {
            size = be32(data, at + 8)? << 32 | be32(data, at + 12)?;
            head = 16;
        } else if size == 0 {
            size = data.len() - at;
        }
        at = match at.checked_add(size) {
            Some(end) if size >= head && end <= data.len() => end,
            _ => return err("file is cut short: a box of the CR3 is missing"),
        };
        found.push((name, start + head..at));
    }
    Ok(found)
}

/// The first part of data in which every part begins with its length, and the rest. A part has at least `head` bytes.
fn split(data: &[u8], head: usize) -> Option<(&[u8], &[u8])> {
    let len = u32::from_le_bytes(*data.first_chunk()?) as usize;
    if len < head {
        return None;
    }
    data.split_at_checked(len)
}

impl<'a> Cr3<'a> {
    pub fn is(data: &[u8]) -> bool {
        data.get(4..12) == Some(b"ftypcrx ")
    }

    pub fn new(data: &'a [u8]) -> Result<Self> {
        let mut file = Self {
            data,
            ..Self::default()
        };
        for (name, inside) in boxes(data, 0)? {
            if name == b"moov" {
                file.movie(&data[inside], 0)?;
            }
        }
        // A smaller raw picture is there as a preview
        let largest = |t: &Track| t.header.as_deref().map(foreign::canon3_frame);
        let mut sizes = Vec::new();
        for t in &file.tracks {
            sizes.push(match largest(t) {
                Some(frame) => frame?.0.samples(),
                None => 0,
            });
        }
        let most = sizes.iter().max().copied().unwrap_or_default();
        let mut sizes = sizes.iter();
        file.tracks
            .retain(|_| sizes.next().is_none_or(|s| *s == 0 || *s == most));
        Ok(file)
    }

    fn movie(&mut self, data: &'a [u8], level: u32) -> Result<()> {
        if level > 6 {
            return err("the boxes of the CR3 are nested too deeply");
        }
        for (name, inside) in boxes(data, 0)? {
            let content = &data[inside];
            match name {
                b"trak" => {
                    self.tracks.push(Track::default());
                    self.movie(content, level + 1)?;
                }
                b"mdia" | b"minf" | b"stbl" => self.movie(content, level + 1)?,
                // Behind the name of Canon's box
                b"uuid" if content.starts_with(&[0x85, 0xc0, 0xb6, 0x87]) => {
                    self.movie(&content[16..], level + 1)?;
                }
                b"CMT1" | b"CMT2" | b"CMT3" | b"CMT4" => {
                    self.lists[usize::from(name[3] - b'1')] = Some(content);
                }
                _ => {}
            }
            let Some(track) = self.tracks.last_mut() else {
                continue;
            };
            match name {
                b"stsz" => {
                    let same = be32(content, 4)?;
                    track.size = if same == 0 { be32(content, 12)? } else { same };
                }
                b"co64" => track.at = be32(content, 8)? << 32 | be32(content, 12)?,
                b"stsd" => {
                    track.notes = content.get(12..16) == Some(b"CTMD");
                    let at = content.windows(4).position(|w| w == b"CMP1");
                    if let Some(at) = at.filter(|at| *at >= 4) {
                        let size = be32(content, at - 4)?.max(8) - 8;
                        track.header = content.get(at + 4..at + 4 + size).map(<[u8]>::to_vec);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn list(&self, i: usize) -> Result<(Tiff<'a>, Ifd)> {
        let Some(data) = self.lists[i] else {
            return err("the CR3 lacks a part of its metadata");
        };
        let (t, first) = Tiff::new(data)?;
        let ifd = t.ifd(first)?;
        Ok((t, ifd))
    }

    /// The tags with Canon's color data. They are in small TIFFs, each in a list in one of the records of the notes.
    fn color_tags(&self) -> Result<(Tiff<'a>, Ifd)> {
        let notes = self.tracks.iter().find(|t| t.notes);
        let mut rest = notes
            .and_then(|t| self.data.get(t.at..t.at.checked_add(t.size)?))
            .unwrap_or_default();
        while let Some((record, later)) = split(rest, 12) {
            rest = later;
            if !matches!(record[4..6], [7..=9, 0]) {
                continue;
            }
            let mut lists = &record[12..];
            while let Some((list, later)) = split(lists, 8) {
                lists = later;
                if list[4..8] != u32::from(MAKER_NOTE).to_le_bytes() {
                    continue;
                }
                let (t, first) = Tiff::new(&list[8..])?;
                let tags = t.ifd(first)?;
                if tags.get(note::COLOR_DATA).is_some() {
                    return Ok((t, tags));
                }
            }
        }
        err("the CR3 has no color data")
    }

    fn raws(&self) -> impl Iterator<Item = (&Track, &Vec<u8>)> {
        self.tracks
            .iter()
            .filter_map(|t| Some((t, t.header.as_ref()?)))
    }
}

impl Container for Cr3<'_> {
    fn frames(&self) -> usize {
        self.raws().count()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        let Some((track, header)) = self.raws().nth(frame) else {
            return err("the CR3 has no sensor data");
        };
        let (shape, bits, cfa) = foreign::canon3_frame(header)?;
        let codec = Codec::Foreign(Coding::Canon3(header.clone()));
        let part = track.at..track.at.saturating_add(track.size);
        common::one_piece(self.data, shape, part, codec, bits, cfa)
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let adobe = self.list(2).is_ok_and(|(t, n)| adobe_rgb(&t, &n));
        let jpegs = self
            .tracks
            .iter()
            .filter(|t| t.header.is_none() && !t.notes);
        let jpegs = jpegs.filter_map(|t| common::preview(self.data, t.at, t.size, adobe));
        Ok(jpegs.collect())
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let ((t, main), (exif_tiff, exif)) = (self.list(0)?, self.list(1)?);
        let (n, note) = self.list(2)?;
        let (color, color_tags) = self.color_tags()?;
        let mut levels = levels(&color, &color_tags)?;
        levels.shown = shown(&n, &note, raw)?;
        let mut tags = common::dng_tags(&t, &main, raw, levels)?;
        let mut exif = Dir::load(&exif_tiff, &exif)?;
        // Its positions count from the start of the small TIFF, of which only the list and the values are the note
        let first = n.u32(4)? as usize;
        let bytes = n.data.get(first..).unwrap_or_default().to_vec();
        let note = Note {
            bytes,
            from: first,
            list: 0,
        };
        exif.set(MAKER_NOTE, Value::Note(note));
        tags.main.set(EXIF_IFD, Value::Dirs(vec![exif]));
        if let Ok((t, gps)) = self.list(3)
            && !gps.entries.is_empty()
        {
            tags.main
                .set(GPS_IFD, Value::Dirs(vec![Dir::load(&t, &gps)?]));
        }
        Ok(tags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_and_records_end_inside_the_data() {
        let data = b"\0\0\0\x0aabcdXY\0\0\0\x08efgh";
        let found = boxes(data, 0).unwrap();
        assert_eq!(found, [(&b"abcd"[..], 8..10), (&b"efgh"[..], 18..18)]);
        assert!(boxes(&data[..9], 0).is_err());
        assert!(boxes(b"\0\0\0\x04abcd", 0).is_err());
        let (first, rest) = split(b"\x05\0\0\0A\x04\0\0\0", 4).unwrap();
        assert_eq!((first.len(), rest.len()), (5, 4));
        assert!(split(b"\x05\0\0\0", 4).is_none() && split(b"\x03\0\0\0", 4).is_none());
    }
}
