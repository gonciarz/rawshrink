//! Pentax PEF, also of the Samsung cameras that Pentax made.

use super::{
    Container, DngTags, PreviewAt, Sensor,
    common::{self, Levels},
};
use crate::{
    Result,
    codec::{Codec, pentax::Table},
    err,
    layout::Shape,
    raw::Raw,
    tiff::{Ifd, Tiff, tags::*},
};

/// Tags of the MakerNote
mod note {
    pub const COLOR_SPACE: u16 = 0x37;
    pub const BLACK: u16 = 0x200;
    pub const WHITE_BALANCE: u16 = 0x201;
    pub const HUFFMAN: u16 = 0x220;
}

pub struct Pef<'a> {
    tiff: Tiff<'a>,
    lists: Vec<Ifd>,
    frames: Vec<Ifd>,
}

/// The MakerNote, with positions from its own start or from the start of the file
struct Note<'a> {
    tiff: Tiff<'a>,
    tags: Ifd,
}

impl<'a> Pef<'a> {
    /// `None` if this is no file of that kind
    pub fn new(tiff: Tiff<'a>, first: usize) -> Result<Option<Self>> {
        let (lists, mut frames) = (tiff.chain(first)?, Vec::new());
        for ifd in &lists {
            for ifd in std::iter::once(ifd.clone()).chain(tiff.dirs(ifd, SUB_IFDS)?) {
                if tiff.int(&ifd, COMPRESSION)? == Some(compression::PENTAX) {
                    frames.push(ifd);
                }
            }
        }
        let file = Self {
            tiff,
            lists,
            frames,
        };
        Ok((!file.frames.is_empty()).then_some(file))
    }

    fn note(&self) -> Result<Note<'a>> {
        let t = &self.tiff;
        let (_, place) = common::exif_and_note(t, &self.lists[0])?;
        let note = &t.data[place.clone()];
        let (tiff, first) = if note.starts_with(b"AOC\0") {
            (*t, place.start + 6)
        } else if note.starts_with(b"PENTAX \0") {
            let le = note.get(8..10) == Some(b"II");
            (Tiff { data: note, le }, 10)
        } else {
            return err("PEF has an unknown kind of MakerNote");
        };
        Ok(Note {
            tags: tiff.ifd(first)?,
            tiff,
        })
    }
}

impl Note<'_> {
    fn table(&self, bits: u32) -> Result<Table> {
        let Some(e) = self.tags.get(note::HUFFMAN) else {
            return err("PEF has no Huffman table");
        };
        let (t, at) = (&self.tiff, e.offset);
        let n = usize::from(t.u16(at)?) + 12;
        if n > 16 {
            return err("PEF has a damaged Huffman table");
        }
        // Codes and then their lengths, behind 14 bytes that say how many there are
        let codes =
            (0..n).map(|i| Ok((t.u16(at + 14 + 2 * i)?, t.bytes(at + 14 + 2 * n + i, 1)?[0])));
        Table::new(codes.collect::<Result<Vec<_>>>()?.into_iter(), bits)
    }
}

impl Container for Pef<'_> {
    fn frames(&self) -> usize {
        self.frames.len()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        let (t, ifd) = (&self.tiff, &self.frames[frame]);
        let shape = Shape {
            width: t.need(ifd, IMAGE_WIDTH)? as usize,
            height: t.need(ifd, IMAGE_LENGTH)? as usize,
            channels: 1,
        };
        let bits = t.need(ifd, BITS_PER_SAMPLE)?;
        let [part] = &t.blocks(ifd, STRIP_OFFSETS, STRIP_BYTE_COUNTS)?[..] else {
            return err("sensor data in several strips or tiles is not supported yet");
        };
        let (exif, _) = common::exif_and_note(t, &self.lists[0])?;
        let color = t.need(ifd, PHOTOMETRIC)? == u32::from(photometric::MOSAIC);
        let cfa = if color {
            common::exif_cfa(t, &exif)?
        } else {
            Vec::new()
        };
        let codec = Codec::Pentax(self.note()?.table(bits)?);
        common::one_piece(t.data, shape, part.clone(), codec, bits, cfa)
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let adobe = self
            .note()
            .and_then(|n| n.tiff.int(&n.tags, note::COLOR_SPACE));
        let adobe = adobe.ok().flatten() == Some(1);
        common::previews(&self.tiff, &self.lists, adobe)
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let Note { tiff, tags } = self.note()?;
        let Some([r, g, _, b]) = common::four(&tiff, &tags, note::WHITE_BALANCE)? else {
            return err("the file has no white balance");
        };
        let levels = Levels {
            gains: [r, g, b],
            black: common::four(&tiff, &tags, note::BLACK)?,
            shown: None,
        };
        common::dng_tags(&self.tiff, &self.lists[0], raw, levels)
    }
}
