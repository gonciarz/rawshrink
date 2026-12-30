//! Samsung SRW.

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

const ROW_TABLE: u16 = 0xa010;

/// Tags of the MakerNote
mod note {
    pub const KEYS: u16 = 0xa020;
    pub const WHITE_BALANCE: u16 = 0xa021;
    pub const BLACK: u16 = 0xa028;
}

pub struct Srw<'a> {
    tiff: Tiff<'a>,
    lists: Vec<Ifd>,
    frames: Vec<Ifd>,
}

impl<'a> Srw<'a> {
    pub fn new(tiff: Tiff<'a>, first: usize) -> Result<Self> {
        let mut lists = tiff.chain(first)?;
        for i in 0..lists.len() {
            lists.extend(tiff.dirs(&lists[i], SUB_IFDS)?);
        }
        let mosaic = lists.iter().filter(|ifd| ifd.get(CFA_PATTERN).is_some());
        let frames = mosaic.cloned().collect();
        Ok(Self {
            tiff,
            lists,
            frames,
        })
    }

    /// Four numbers, which are stored with a key added to each
    fn unlocked(&self, tag: u16) -> Result<Option<[u32; 4]>> {
        let (_, note) = common::exif_and_note(&self.tiff, &self.lists[0])?;
        let t = Tiff {
            data: &self.tiff.data[note.start..],
            le: self.tiff.le,
        };
        let list = t.ifd(0)?;
        let (Some(value), Some(key)) = (list.get(tag), list.get(note::KEYS)) else {
            return Ok(None);
        };
        let mut out = [0; 4];
        for (i, v) in out.iter_mut().enumerate() {
            *v = t
                .u32(value.offset + 4 * i)?
                .wrapping_sub(t.u32(key.offset + 4 * i)?);
        }
        Ok(out.iter().all(|v| *v < 1 << 16).then_some(out))
    }
}

impl Container for Srw<'_> {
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
        let coding = match (t.need(ifd, COMPRESSION)?, t.int(ifd, ROW_TABLE)?) {
            (32770, Some(table)) => {
                // These have their low byte first in every file
                let t = Tiff { le: true, ..*t };
                let row = |i| t.u32(table as usize + 4 * i);
                Coding::SamsungRows((0..shape.height).map(row).collect::<Result<_>>()?)
            }
            (32772, _) => Coding::SamsungHuffman,
            (32773, _) => Coding::SamsungBlocks,
            (kind, _) => return err(format!("compression {kind} is not supported yet")),
        };
        let colors = ifd.get(CFA_PATTERN).map(|e| t.value_bytes(e)).transpose()?;
        // Two kinds of sensor are described wrongly in some files; the brightness of the pixels shows it
        let colors = match (shape.width, shape.height) {
            (_, 3714) => Some(&[1, 0, 2, 1][..]),
            (5664, 3710) => Some(&[0, 1, 1, 2][..]),
            _ => colors,
        };
        let Some(cfa) = colors.and_then(common::mosaic) else {
            return err("the file doesn't say which color the pixels have");
        };
        common::one_piece(
            t.data,
            shape,
            part.clone(),
            Codec::Foreign(coding),
            bits,
            cfa,
        )
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let others = self
            .lists
            .iter()
            .filter(|ifd| ifd.get(CFA_PATTERN).is_none());
        let others: Vec<Ifd> = others.cloned().collect();
        common::previews(&self.tiff, &others, false)
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let Some([r, g, _, b]) = self.unlocked(note::WHITE_BALANCE)? else {
            return err("the file has no white balance");
        };
        let levels = Levels {
            gains: [r, g, b],
            black: self.unlocked(note::BLACK)?,
            shown: None,
        };
        common::dng_tags(&self.tiff, &self.lists[0], raw, levels)
    }
}
