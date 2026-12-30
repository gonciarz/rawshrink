//! Fujifilm RAF: a header, a JPEG with the metadata, a list of records and the sensor data.

use super::{
    Container, DngTags, PreviewAt, Sensor,
    common::{self, Levels},
};
use crate::{
    Result,
    camera::Area,
    codec::{
        Codec,
        foreign::Coding,
        plain::{Order, Packing},
    },
    err,
    layout::Shape,
    raw::Raw,
    tiff::{Ifd, Tiff},
};

/// Positions in the header
mod head {
    pub const JPEG: usize = 0x54;
    pub const RECORDS: usize = 0x5c;
    pub const SENSOR: usize = 0x64;
    /// Sensor data of a second picture
    pub const SECOND: usize = 0x78;
}

/// The records
const SHOWN_FROM: u16 = 0x110;
const SHOWN_SIZE: u16 = 0x111;
const XTRANS: u16 = 0x131;

/// Tags of the sensor part
mod own {
    pub const LIST: u16 = 0xf000;
    pub const WIDTH: u16 = 0xf001;
    pub const HEIGHT: u16 = 0xf002;
    pub const BITS: u16 = 0xf003;
    pub const DATA: u16 = 0xf007;
    pub const LENGTH: u16 = 0xf008;
    pub const BLACK: u16 = 0xf00a;
    pub const GAINS: u16 = 0xf00e;
}

pub struct Raf<'a> {
    data: &'a [u8],
}

impl<'a> Raf<'a> {
    pub fn is(data: &[u8]) -> bool {
        data.starts_with(b"FUJIFILMCCD-RAW")
    }

    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    /// Numbers in the header and the records have their high byte first
    fn number(&self, at: usize) -> Result<usize> {
        Ok(Tiff {
            data: self.data,
            le: false,
        }
        .u32(at)? as usize)
    }

    /// The tags of the sensor part, whose positions count from its start, and where that is
    fn sensor_tags(&self) -> Result<(Tiff<'a>, Ifd, usize)> {
        let start = self.number(head::SENSOR)?;
        let Ok((t, first)) = Tiff::new(self.data.get(start..).unwrap_or_default()) else {
            return err("RAF of a camera this old is not supported");
        };
        let list = t.need(&t.ifd(first)?, own::LIST)? as usize;
        Ok((t, t.ifd(list)?, start))
    }

    fn record(&self, wanted: u16) -> Result<Option<&'a [u8]>> {
        let t = Tiff {
            data: self.data,
            le: false,
        };
        let mut at = self.number(head::RECORDS)?;
        let n = t.u32(at)?;
        at += 4;
        for _ in 0..n.min(255) {
            let (tag, len) = (t.u16(at)?, usize::from(t.u16(at + 2)?));
            if tag == wanted {
                return t.bytes(at + 4, len).map(Some);
            }
            at += 4 + len;
        }
        Ok(None)
    }

    /// The part of the frame that the JPEG shows
    fn shown(&self) -> Result<Option<Area>> {
        // Rows before columns
        let pair = |tag| {
            Ok::<_, crate::Error>(match self.record(tag)? {
                Some([a, b, c, d]) => Some((
                    u16::from_be_bytes([*a, *b]).into(),
                    u16::from_be_bytes([*c, *d]).into(),
                )),
                _ => None,
            })
        };
        let (from, size) = (pair(SHOWN_FROM)?, pair(SHOWN_SIZE)?);
        Ok(from.zip(size).map(|((y, x), (h, w))| (x, y, w, h)))
    }

    fn jpeg(&self) -> Result<(usize, usize)> {
        Ok((self.number(head::JPEG)?, self.number(head::JPEG + 4)?))
    }
}

impl Container for Raf<'_> {
    fn frames(&self) -> usize {
        let second = self.number(head::SECOND).unwrap_or(0) != 0;
        let has_field = self.jpeg().is_ok_and(|(at, _)| at > head::SECOND);
        if second && has_field { 2 } else { 1 }
    }

    fn sensor(&self, _: usize) -> Result<Sensor> {
        let (t, list, start) = self.sensor_tags()?;
        let shape = Shape {
            width: t.need(&list, own::WIDTH)? as usize,
            height: t.need(&list, own::HEIGHT)? as usize,
            channels: 1,
        };
        let at = start.saturating_add(t.need(&list, own::DATA)? as usize);
        let part = at..at.saturating_add(t.need(&list, own::LENGTH)? as usize);
        let mut uncompressed = false;
        if self.data.get(at..at + 2) != Some(b"IS") {
            if part.len() != 2 * shape.samples() {
                return err("RAF with packed uncompressed raw data is not supported");
            }
            uncompressed = true;
        }
        // The cameras without X-Trans begin with red
        let (size, colors) = match self.record(XTRANS)? {
            Some(colors) if colors.len() == 36 && colors.iter().all(|c| *c < 3) => {
                // Stored back to front
                (6, colors.iter().rev().copied().collect())
            }
            Some(_) => return err("RAF has an unknown mosaic"),
            None => (2, vec![0, 1, 1, 2]),
        };
        let mut square = [[0; 6]; 6];
        for (y, row) in square.iter_mut().enumerate() {
            for (x, color) in row.iter_mut().enumerate() {
                *color = colors[y % size * size + x % size];
            }
        }
        let cfa = [size as u32; 2]
            .into_iter()
            .chain(colors.iter().map(|c| (*c).into()));
        let bits = t.need(&list, own::BITS)?;
        let codec = match uncompressed {
            true => Codec::Plain(Packing::new(Order::Words { le: true }, bits, shape.width)?),
            false => Codec::Foreign(Coding::Fujifilm(square)),
        };
        common::one_piece(self.data, shape, part, codec, bits, cfa.collect())
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let (at, len) = self.jpeg()?;
        Ok(common::preview(self.data, at, len, false)
            .into_iter()
            .collect())
    }

    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let (t, list, _) = self.sensor_tags()?;
        let Some([g, r, b]) = t
            .ints(&list, own::GAINS)?
            .and_then(|v| v.first_chunk().copied())
        else {
            return err("the file has no white balance");
        };
        // One value for each position of the mosaic
        let black = t.ints(&list, own::BLACK)?.unwrap_or_default();
        let black = match black[..] {
            [first, ..] if black.iter().all(|v| *v == first) => Some([first; 4]),
            [r, g, g2, b] if raw.cfa == [2, 2, 0, 1, 1, 2] => Some([r, g, g2, b]),
            [] => None,
            _ => return err("the file has an unknown kind of black level"),
        };
        let levels = Levels {
            gains: [r, g, b],
            black,
            shown: self.shown()?,
        };
        let (at, len) = self.jpeg()?;
        let jpeg = self
            .data
            .get(at..at.saturating_add(len))
            .unwrap_or_default();
        match common::jpeg_exif(jpeg) {
            Some((t, root)) => common::dng_tags(&t, &root, raw, levels),
            None => err("RAF has no metadata"),
        }
    }
}
