//! Panasonic RW2: a TIFF with another mark at its start and its own numbers for the tags.

use super::{
    Container, DngTags, PreviewAt, Sensor,
    common::{self, Levels},
};
use crate::{
    Result,
    codec::{
        Codec,
        foreign::{Coding, Panasonic8, Strip, panasonic_blocks},
    },
    err,
    layout::Shape,
    raw::Raw,
    tiff::{Ifd, Tiff},
};

mod own {
    pub const WIDTH: u16 = 0x02;
    pub const HEIGHT: u16 = 0x03;
    pub const MOSAIC: u16 = 0x09;
    pub const BITS: u16 = 0x0a;
    pub const BLACK: [u16; 3] = [0x1c, 0x1d, 0x1e];
    pub const GAINS: [u16; 3] = [0x24, 0x25, 0x26];
    pub const FORMAT: u16 = 0x2d;
    pub const JPEG: u16 = 0x2e;
    pub const DATA: u16 = 0x118;

    // Only raw format 8
    pub const SLOPES: u16 = 0x39;
    pub const POINTS: u16 = 0x3a;
    pub const CLIP: u16 = 0x3b;
    pub const START: u16 = 0x3c;
    pub const CODES: u16 = 0x40;
    pub const SHIFTS: u16 = 0x41;
    pub const ACROSS: u16 = 0x42;
    pub const DOWN: u16 = 0x43;
    pub const STRIP_AT: u16 = 0x44;
    pub const STRIP_ORIGIN: u16 = 0x45;
    pub const STRIP_BITS: u16 = 0x46;
    pub const STRIP_WIDTH: u16 = 0x47;
    pub const STRIP_HEIGHT: u16 = 0x48;
}

pub struct Rw2<'a> {
    tiff: Tiff<'a>,
    root: Ifd,
}

impl<'a> Rw2<'a> {
    pub fn is(data: &[u8]) -> bool {
        data.starts_with(b"IIU\0")
    }

    pub fn new(data: &'a [u8]) -> Result<Self> {
        let tiff = Tiff { data, le: true };
        let root = tiff.ifd(tiff.u32(4)? as usize)?;
        Ok(Self { tiff, root })
    }

    fn need(&self, tag: u16) -> Result<u32> {
        self.tiff.need(&self.root, tag)
    }

    /// A list with its length in front, of numbers with `size` bytes
    fn list(&self, tag: u16, size: usize) -> Result<Vec<u32>> {
        let Some(e) = self.root.get(tag) else {
            return err(format!("tag {tag} is missing"));
        };
        let (t, n) = (&self.tiff, usize::from(self.tiff.u16(e.offset)?));
        if t.value_bytes(e)?.len() < 2 + n * size {
            return err(format!("tag {tag} is cut short"));
        }
        let number = |i| match size {
            2 => t.u16(e.offset + 2 + 2 * i).map(u32::from),
            _ => t.u32(e.offset + 2 + 4 * i),
        };
        (0..n).map(number).collect()
    }

    fn format_8(&self) -> Result<(Panasonic8, std::ops::Range<usize>)> {
        let (slopes, points) = (self.list(own::SLOPES, 4)?, self.list(own::POINTS, 4)?);
        let straight = slopes.iter().all(|s| *s == 0x10000) && points.iter().all(|p| *p == 0);
        if !straight || self.need(own::CLIP)? < 0xffff {
            return err(
                "this kind of Panasonic raw changes its values with a curve, which is not supported yet",
            );
        }
        let mut start = [0; 4];
        for (i, v) in start.iter_mut().enumerate() {
            *v = self.need(own::START + i as u16)? as u16;
        }
        let codes = self.list(own::CODES, 4)?.into_iter();
        let codes = codes.map(|v| ((v & 0xffff).min(16) as u8, (v >> 16 & 0xfff) as u16));
        let shifts = self
            .list(own::SHIFTS, 2)?
            .into_iter()
            .map(|v| v.min(64) as u8);
        let (at, origin) = (
            self.list(own::STRIP_AT, 4)?,
            self.list(own::STRIP_ORIGIN, 4)?,
        );
        let bits = self.list(own::STRIP_BITS, 4)?;
        let (widths, heights) = (
            self.list(own::STRIP_WIDTH, 2)?,
            self.list(own::STRIP_HEIGHT, 2)?,
        );
        let n = (self.need(own::ACROSS)? as usize)
            .saturating_mul(self.need(own::DOWN)?.max(1) as usize);
        let lists = [&at, &origin, &bits, &widths, &heights];
        if n == 0 || n > 64 || lists.iter().any(|l| l.len() < n) {
            return err("the strips of the sensor data are not described");
        }
        let mut strips: Vec<Strip> = (0..n)
            .map(|i| Strip {
                coded: at[i] as usize..at[i] as usize + (bits[i] as usize).div_ceil(8),
                bits: bits[i].into(),
                left: origin[i] & 0xffff,
                top: origin[i] >> 16,
                width: widths[i],
                height: heights[i],
            })
            .collect();
        let first = strips
            .iter()
            .map(|s| s.coded.start)
            .min()
            .unwrap_or_default();
        let end = strips.iter().map(|s| s.coded.end).max().unwrap_or_default();
        for s in &mut strips {
            s.coded = s.coded.start - first..s.coded.end - first;
        }
        let coding = Panasonic8 {
            start,
            codes: codes.collect(),
            shifts: shifts.collect(),
            strips,
        };
        Ok((coding, first..end))
    }

    fn jpeg(&self) -> Result<Option<PreviewAt>> {
        let Some(e) = self.root.get(own::JPEG) else {
            return Ok(None);
        };
        let len = self.tiff.value_bytes(e)?.len();
        Ok(common::preview(self.tiff.data, e.offset, len, false))
    }
}

impl Container for Rw2<'_> {
    fn frames(&self) -> usize {
        1
    }

    fn sensor(&self, _: usize) -> Result<Sensor> {
        let shape = Shape {
            width: self.need(own::WIDTH)? as usize,
            height: self.need(own::HEIGHT)? as usize,
            channels: 1,
        };
        let bits = self.need(own::BITS)?;
        let cfa = match self.need(own::MOSAIC)? {
            1 => vec![2, 2, 0, 1, 1, 2],
            2 => vec![2, 2, 1, 0, 2, 1],
            3 => vec![2, 2, 1, 2, 0, 1],
            4 => vec![2, 2, 2, 1, 1, 0],
            _ => return err("the file doesn't say which color the pixels have"),
        };
        if self.root.get(own::DATA).is_none() {
            return err("Panasonic raws this old are not supported");
        }
        let format = self.need(own::FORMAT)?;
        let (coding, part) = if format == 8 {
            let (coding, part) = self.format_8()?;
            (Coding::Panasonic8(Box::new(coding)), part)
        } else {
            if !matches!(bits, 12 | 14) {
                return err(format!("Panasonic raws with {bits} bits are not supported"));
            }
            let at = self.need(own::DATA)? as usize;
            let mut len = Coding::panasonic_len(format, bits, shape)?;
            if matches!(format, 4 | 5) {
                len = panasonic_blocks(len);
            }
            (Coding::Panasonic { format, bits }, at..at + len)
        };
        common::one_piece(
            self.tiff.data,
            shape,
            part,
            Codec::Foreign(coding),
            bits,
            cfa,
        )
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        Ok(self.jpeg()?.into_iter().collect())
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let value = |tag| self.tiff.int(&self.root, tag);
        let [Some(r), Some(g), Some(b)] = [
            value(own::GAINS[0])?,
            value(own::GAINS[1])?,
            value(own::GAINS[2])?,
        ] else {
            return err("the file has no white balance");
        };
        let black = [
            value(own::BLACK[0])?,
            value(own::BLACK[1])?,
            value(own::BLACK[2])?,
        ];
        // Raw format 4 names it 15 too low, and older cameras not at all: the dark borders of the sensor show that
        let [r_dark, g_dark, b_dark] = match (self.need(own::FORMAT)?, black) {
            (4, _) => black.map(|v| v.unwrap_or(0) + 15),
            (_, [Some(r), Some(g), Some(b)]) if r > 0 => [r, g, b],
            _ => return err("the file has no black level"),
        };
        let black = Some([r_dark, g_dark, g_dark, b_dark]);
        let levels = Levels {
            gains: [r, g, b],
            black,
            shown: None,
        };
        // The preview has all of the EXIF data, the file itself only a part and no MakerNote
        let jpeg = self.jpeg()?.map(|p| &self.tiff.data[p.at..p.at + p.len]);
        match jpeg.and_then(common::jpeg_exif) {
            Some((t, root)) => common::dng_tags(&t, &root, raw, levels),
            None => common::dng_tags(&self.tiff, &self.root, raw, levels),
        }
    }
}
