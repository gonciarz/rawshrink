//! Codecs: coded sensor data to samples, and samples back to the same bytes.
//! They get their data and parameters from the caller and never look into the file themselves.

use crate::{
    Result, err,
    layout::{Block, Shape},
};

pub mod canon;
pub mod foreign;
mod jxl;
pub mod ljpeg;
pub mod nikon;
mod nikon_huffman;
pub mod pentax;
pub mod plain;

/// How sensor data is coded, with everything needed to decode it
pub enum Codec {
    LosslessJpeg,
    Nikon(nikon::Params),
    /// Lossless JPEG that holds the frame in upright slices
    Canon(canon::Slices),
    Pentax(pentax::Table),
    Plain(plain::Packing),
    /// Decoded by a library, which can't write it
    Foreign(foreign::Coding),
    JpegXl,
}

impl Codec {
    pub fn name(&self) -> &'static str {
        match self {
            Self::LosslessJpeg => "lossless JPEG",
            Self::Nikon(p) if p.rounded() => "Nikon lossy (rounded by the camera)",
            Self::Nikon(_) => "Nikon lossless",
            Self::Canon(_) => "Canon lossless JPEG",
            Self::Pentax(_) => "Pentax lossless",
            Self::Plain(_) => "uncompressed",
            Self::Foreign(c) => c.name(),
            Self::JpegXl => "JPEG XL",
        }
    }

    /// Decode one strip or tile. With `prove` the samples are encoded again and compared
    /// with the coded data, if the codec can do that.
    pub fn decode(&self, coded: &[u8], shape: Shape, prove: bool) -> Result<Block> {
        match self {
            Self::LosslessJpeg => ljpeg::decode(coded, prove),
            Self::Nikon(p) => p.decode(coded, shape, prove),
            Self::Canon(s) => s.decode(coded, shape, prove),
            Self::Pentax(t) => t.decode(coded, shape, prove),
            Self::Plain(p) => p.decode(coded, shape, prove),
            Self::Foreign(c) => c.decode(coded, shape),
            Self::JpegXl => jxl::decode(coded, shape.channels),
        }
    }

    /// The bytes of `Block::coded`. `original` is the coded data they belong to; only what
    /// lies outside of that range is used.
    pub fn encode(&self, original: &[u8], shape: Shape, samples: &[u16]) -> Result<Vec<u8>> {
        match self {
            Self::LosslessJpeg => ljpeg::encode(original, samples),
            Self::Nikon(p) => p.encode(shape, samples),
            Self::Canon(s) => s.encode(original, shape, samples),
            Self::Pentax(t) => t.encode(shape, samples),
            Self::Plain(p) => Ok(p.encode(shape, samples)),
            Self::Foreign(c) => err(format!("{} can't be written, only read", c.name())),
            Self::JpegXl => err("JPEG XL can't be rebuilt byte for byte"),
        }
    }
}
