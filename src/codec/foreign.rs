//! Codings that the library `flashraw-codecs` reads. It can't write them, so there is no way back
//! to the original. Only this file knows the library.

use std::{fmt::Display, ops::Range};

use flashraw_codecs::{
    canon_crx::{self, CrxHeader},
    fuji_compressed::FujiCompressed,
    olympus::{self, OlympusParams},
    panasonic::{self, BlockedStream, V8Decoder, V8Params, V8Strip},
    samsung,
};

use crate::{
    Result, err,
    layout::{Block, Shape},
};

pub enum Coding {
    /// Values of the tags 0x640 to 0x653
    Olympus([Option<u32>; 14]),
    /// Raw format 4 to 7 with 12 or 14 bits
    Panasonic {
        format: u32,
        bits: u32,
    },
    Panasonic8(Box<Panasonic8>),
    /// Start of each row in the coded data
    SamsungRows(Vec<u32>),
    SamsungHuffman,
    SamsungBlocks,
    /// Color of each position of a 6x6 square
    Fujifilm([[u8; 6]; 6]),
    /// The CMP1 box, without its length and name
    Canon3(Vec<u8>),
}

/// Raw format 8: strips side by side, each with its own place in the coded data
pub struct Panasonic8 {
    pub start: [u16; 4],
    /// Length and code of each symbol
    pub codes: Vec<(u8, u16)>,
    pub shifts: Vec<u8>,
    pub strips: Vec<Strip>,
}

pub struct Strip {
    pub coded: Range<usize>,
    pub bits: u64,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Block size of Panasonic's formats 4 and 5, and where the halves of a block change places
const BLOCK: usize = 0x4000;
const SPLIT: usize = 0x2008;

fn failed(e: impl Display) -> crate::Error {
    format!("the sensor data can't be decoded: {e}").into()
}

impl Coding {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Olympus(_) => "Olympus lossless",
            Self::Panasonic { .. } | Self::Panasonic8(_) => "Panasonic compressed",
            Self::SamsungRows(_) | Self::SamsungHuffman | Self::SamsungBlocks => {
                "Samsung compressed"
            }
            Self::Fujifilm(_) => "Fujifilm compressed",
            Self::Canon3(_) => "Canon CR3",
        }
    }

    /// Values can be larger than the file's number of bits allows
    pub fn exceeds_bits(&self) -> bool {
        matches!(self, Self::Panasonic { .. } | Self::Panasonic8(_))
    }

    /// JPEG XL without loss makes the data clearly smaller
    pub fn gains(&self) -> bool {
        !matches!(self, Self::Fujifilm(_) | Self::Canon3(_))
    }

    /// The camera rounded the values before it stored them
    pub fn rounded(&self, coded: &[u8]) -> bool {
        match self {
            Self::Fujifilm(_) => FujiCompressed::new(coded).is_ok_and(|f| !f.header.lossless),
            Self::Canon3(header) => CrxHeader::parse(header).is_ok_and(|h| h.levels > 0),
            Self::Panasonic { format, .. } => matches!(format, 4 | 6),
            _ => false,
        }
    }

    /// Bytes that Panasonic's formats 4 to 7 need
    pub fn panasonic_len(format: u32, bits: u32, shape: Shape) -> Result<usize> {
        let (w, h) = (shape.width, shape.height);
        let packed = match bits {
            12 => 10,
            _ => 9,
        };
        Ok(match format {
            4 => (w * h).div_ceil(14) * 16,
            5 => w.div_ceil(packed) * h * 16,
            6 => w / if bits == 12 { 14 } else { 11 } * h * 16,
            7 => w / packed * h * 16,
            _ => return err(format!("Panasonic raw format {format} is not supported")),
        })
    }

    pub fn decode(&self, coded: &[u8], shape: Shape) -> Result<Block> {
        let (w, h) = (shape.width, shape.height);
        let mut out = vec![0; shape.samples()];
        match self {
            Self::Olympus(tags) => {
                let params = OlympusParams::from_tags(tags);
                olympus::decode_with(coded, &params, &mut out, w, h, true).map_err(failed)?;
            }
            Self::Panasonic { format, bits } => {
                // The library fills up what is missing at the end
                if coded.len() < Self::panasonic_len(*format, *bits, shape)? {
                    return err("file is cut short: sensor data is missing");
                }
                let blocks = || BlockedStream::new(coded, SPLIT);
                match format {
                    4 => blocks().and_then(|b| panasonic::decode_v4(&b, w, h, &mut out, true)),
                    5 => {
                        blocks().and_then(|b| panasonic::decode_v5(&b, *bits, w, h, &mut out, true))
                    }
                    6 => panasonic::decode_v6(coded, *bits, w, h, &mut out, true),
                    _ => panasonic::decode_v7(coded, *bits, w, h, &mut out, true),
                }
                .map_err(failed)?;
            }
            Self::Panasonic8(p) => p.decode(coded, w, h, &mut out)?,
            Self::SamsungRows(rows) => {
                // The library reads ones where there is no data
                let within = |i: usize| rows.get(i).map_or(coded.len(), |r| *r as usize);
                if rows.len() != h || (0..h).any(|i| within(i) >= within(i + 1)) {
                    return err("the rows of the sensor data are not where the file says");
                }
                samsung::decode_v0_with(coded, rows, w, h, &mut out, true).map_err(failed)?;
            }
            Self::SamsungHuffman => {
                if samsung::decode_v1(coded, w, h, &mut out)
                    .map_err(failed)?
                    .is_some()
                {
                    return err("the sensor data ends before the last pixel");
                }
            }
            Self::SamsungBlocks => {
                samsung::decode_v2(coded, w, h, &mut out).map_err(failed)?;
            }
            Self::Fujifilm(colors) => {
                let data = FujiCompressed::new(coded).map_err(failed)?;
                let (w, h) = (w as u32, h as u32);
                data.decode(&mut out, w, h, colors, true).map_err(failed)?;
            }
            Self::Canon3(header) => {
                let header = CrxHeader::parse(header).map_err(failed)?;
                if (header.width as usize, header.height as usize) != (w, h) {
                    return err("the CR3 describes its sensor data in two ways");
                }
                canon_crx::decode(&header, coded, &mut out, true).map_err(failed)?;
            }
        }
        let mut block = Block::new(w * shape.channels, h, out);
        block.coded = 0..coded.len();
        Ok(block)
    }
}

impl Panasonic8 {
    fn decode(&self, coded: &[u8], w: usize, h: usize, out: &mut [u16]) -> Result<()> {
        let params = V8Params {
            // Leaves the values as they are stored; the container refuses files with another curve
            gamma_points: [0; 6],
            gamma_slopes: [0x10000; 6],
            clip: 0xffff,
            initial: self.start,
            codes: self.codes.clone(),
            shift_down: self.shifts.clone(),
        };
        let strips = self
            .strips
            .iter()
            .map(|s| match coded.get(s.coded.clone()) {
                Some(data) => Ok(V8Strip {
                    data,
                    bits: s.bits,
                    left: s.left,
                    top: s.top,
                    width: s.width,
                    height: s.height,
                }),
                None => err("file is cut short: sensor data is missing"),
            });
        let strips = strips.collect::<Result<Vec<_>>>()?;
        let covered: usize = strips
            .iter()
            .map(|s| s.width as usize * s.height as usize)
            .sum();
        if covered != w * h {
            return err("the strips of the sensor data don't fill the frame");
        }
        let decoder = V8Decoder::new(&params).map_err(failed)?;
        decoder.decode(&strips, out, w, h, true).map_err(failed)
    }
}

/// Bytes from the start of the sensor data to the end of its last block, for formats 4 and 5
pub fn panasonic_blocks(len: usize) -> usize {
    len.div_ceil(BLOCK) * BLOCK
}

/// Size, bits and mosaic (as in DNG) that a CMP1 box names
pub fn canon3_frame(header: &[u8]) -> Result<(Shape, u32, Vec<u32>)> {
    let h = CrxHeader::parse(header).map_err(failed)?;
    let shape = Shape {
        width: h.width as usize,
        height: h.height as usize,
        channels: 1,
    };
    let colors = match h.cfa_layout {
        0 => [0, 1, 1, 2],
        1 => [1, 0, 2, 1],
        2 => [1, 2, 0, 1],
        _ => [2, 1, 1, 0],
    };
    Ok((shape, h.bits.into(), [vec![2, 2], colors.to_vec()].concat()))
}
