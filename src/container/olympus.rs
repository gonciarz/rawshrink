//! Olympus and OM System ORF: a TIFF with another mark at its start.

use super::{
    Container, DngTags, PreviewAt, Sensor,
    common::{self, Levels},
};
use crate::{
    Result,
    codec::{Codec, foreign::Coding},
    err,
    layout::Shape,
    raw::Raw,
    tiff::{Ifd, Tiff, tags::*},
};

/// Tags of the MakerNote and of the lists in it
mod note {
    pub const SETTINGS: u16 = 0x2020;
    pub const PREVIEW: u16 = 0x101;
    pub const PREVIEW_LENGTH: u16 = 0x102;

    pub const PROCESSING: u16 = 0x2040;
    pub const WHITE_BALANCE: u16 = 0x100;
    pub const BLACK: u16 = 0x600;
    pub const BITS: u16 = 0x611;
    pub const SHOWN: [u16; 4] = [0x612, 0x613, 0x614, 0x615];
    pub const CODING: [u16; 14] = [
        0x640, 0x641, 0x642, 0x643, 0x644, 0x645, 0x646, 0x647, 0x648, 0x649, 0x650, 0x651, 0x652,
        0x653,
    ];
}

pub struct Orf<'a> {
    tiff: Tiff<'a>,
    root: Ifd,
}

impl<'a> Orf<'a> {
    pub fn is(data: &[u8]) -> bool {
        [b"IIRO", b"IIRS"].iter().any(|m| data.starts_with(*m))
    }

    pub fn new(data: &'a [u8]) -> Result<Self> {
        let tiff = Tiff { data, le: true };
        let root = tiff.ifd(tiff.u32(4)? as usize)?;
        Ok(Self { tiff, root })
    }

    /// One of the lists in the MakerNote, whose positions count from its start, and where it starts
    fn list(&self, tag: u16) -> Result<(Tiff<'a>, Ifd, usize)> {
        let (_, place) = common::exif_and_note(&self.tiff, &self.root)?;
        // Previews may lie behind the note
        let note = &self.tiff.data[place.start..];
        let first = if note.starts_with(b"OLYMPUS\0II") {
            12
        } else if note.starts_with(b"OM SYSTEM\0\0\0II") {
            16
        } else {
            return err("ORF of a camera this old is not supported");
        };
        let t = Tiff {
            data: note,
            le: true,
        };
        let list = t.ifd(first)?;
        let Some(e) = list.get(tag) else {
            return err("the MakerNote of the ORF lacks a list");
        };
        let at = match e.kind {
            7 => e.offset,
            _ => t.need(&list, tag)? as usize,
        };
        Ok((t, t.ifd(at)?, place.start))
    }
}

impl Container for Orf<'_> {
    fn frames(&self) -> usize {
        1
    }

    fn sensor(&self, _: usize) -> Result<Sensor> {
        let (t, ifd) = (&self.tiff, &self.root);
        let shape = Shape {
            width: t.need(ifd, IMAGE_WIDTH)? as usize,
            height: t.need(ifd, IMAGE_LENGTH)? as usize,
            channels: 1,
        };
        let [part] = &t.blocks(ifd, STRIP_OFFSETS, STRIP_BYTE_COUNTS)?[..] else {
            return err("sensor data in several strips or tiles is not supported yet");
        };
        // The files call compressed data uncompressed; only its length tells
        let words = t.need(ifd, BITS_PER_SAMPLE)? == 16;
        if !words || t.need(ifd, COMPRESSION)? != 1 || part.len() >= 2 * shape.samples() {
            return err("uncompressed raw data is not supported yet");
        }
        let (m, list, _) = self.list(note::PROCESSING)?;
        let bits = m.need(&list, note::BITS)?;
        let mut coding = [None; 14];
        for (value, tag) in coding.iter_mut().zip(note::CODING) {
            *value = m.int(&list, tag)?;
        }
        let (exif, _) = common::exif_and_note(t, ifd)?;
        let cfa = common::exif_cfa(t, &exif)?;
        let codec = Codec::Foreign(Coding::Olympus(coding));
        common::one_piece(t.data, shape, part.clone(), codec, bits, cfa)
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let (m, list, start) = self.list(note::SETTINGS)?;
        let (at, len) = (
            m.int(&list, note::PREVIEW)?,
            m.int(&list, note::PREVIEW_LENGTH)?,
        );
        let (Some(at), Some(len)) = (at, len) else {
            return Ok(Vec::new());
        };
        let (exif, _) = common::exif_and_note(&self.tiff, &self.root)?;
        // Not sRGB
        let adobe = self.tiff.int(&exif, COLOR_SPACE)? == Some(2);
        let found = common::preview(self.tiff.data, start + at as usize, len as usize, adobe);
        Ok(found.into_iter().collect())
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let (m, list, _) = self.list(note::PROCESSING)?;
        let gains = m.ints(&list, note::WHITE_BALANCE)?.unwrap_or_default();
        let [r, b, ..] = gains[..] else {
            return err("the file has no white balance");
        };
        // Written for 12 bits, also in files with 14
        let more = raw.bits.saturating_sub(12);
        let black = common::four(&m, &list, note::BLACK)?.map(|b| b.map(|v| v << more));
        let mut shown = [0; 4];
        for (value, tag) in shown.iter_mut().zip(note::SHOWN) {
            *value = m.int(&list, tag)?.unwrap_or_default();
        }
        let levels = Levels {
            gains: [r, 256, b],
            black,
            shown: Some(shown.into()),
        };
        common::dng_tags(&self.tiff, &self.root, raw, levels)
    }
}
