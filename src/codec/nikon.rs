//! Nikon's compressed NEF: Huffman coded, without loss or rounded by the camera.

use super::nikon_huffman as huffman;
use crate::{
    Result, err,
    layout::{Block, Shape},
    raw::Proof,
};

/// How far values behind the split row may lie outside the curve
const OVERSHOOT: u16 = 16;

/// What the MakerNote says about the coding
pub struct Params {
    pub bits: u32,
    /// Number of the Huffman table; the next one is used from the split row on
    pub table: usize,
    pub start: [[i32; 2]; 2],
    /// Row where the Huffman table changes, 0 if it does not
    pub split: usize,
    /// Brightness of each stored value and one more, if the camera rounded them; otherwise empty
    pub curve: Vec<u32>,
}

impl Params {
    /// The camera rounded the values before it coded them
    pub fn rounded(&self) -> bool {
        !self.curve.is_empty()
    }

    pub fn decode(&self, coded: &[u8], shape: Shape, prove: bool) -> Result<Block> {
        let (w, h) = (shape.width, shape.height);
        let out = huffman::decode(coded, w, h, self.bits, self.table, self.start, self.split)?;
        if out.bits_consumed > coded.len() * 8 {
            return err("NEF raw data ends before the last pixel");
        }
        self.check(&out.pixels, w)?;
        let mut block = Block::new(w, h, out.pixels);
        block.coded = 0..coded.len();
        if prove {
            let again = self.encode(shape, &block.samples)?;
            let same = same_bits(&again, coded, out.bits_consumed);
            block.proof = Proof::of(true, same);
            if same && again != coded {
                // Some cameras leave filler in the last byte and behind it
                block.coded.end = out.bits_consumed / 8;
            }
        }
        Ok(block)
    }

    pub fn encode(&self, shape: Shape, samples: &[u16]) -> Result<Vec<u8>> {
        let (w, h) = (shape.width, shape.height);
        Ok(huffman::encode(
            samples, w, h, self.bits, self.table, self.start, self.split,
        )?)
    }

    /// Values that the camera can't have written show damaged data
    fn check(&self, samples: &[u16], width: usize) -> Result<()> {
        let limit = match self.curve.len() {
            0 => 1 << self.bits,
            len => len as u32 - 1,
        };
        // The coarser table behind the split row may overshoot the curve a little
        let split = match self.split {
            0 => samples.len(),
            row => samples.len().min(row * width),
        };
        let (before, after) = samples.split_at(split);
        let far =
            |s: &u16| u32::from(s.wrapping_add(OVERSHOOT)) >= limit + 2 * u32::from(OVERSHOOT);
        if before.iter().any(|s| u32::from(*s) >= limit) || after.iter().any(far) {
            return err("NEF raw data is damaged");
        }
        Ok(())
    }

    /// The curve as a table for every value that occurs in `samples`
    pub fn linearization(&self, samples: &[u16]) -> Vec<u32> {
        let mut curve = self.curve.clone();
        if samples.iter().any(|s| *s >= 0x8000) {
            // Values below 0 are stored as 65535 and down; they are as dark as 0
            let ends = [curve.last(), curve.first()].map(|v| v.copied().unwrap_or_default());
            curve.resize(0x8000, ends[0]);
            curve.resize(0x10000, ends[1]);
        }
        curve
    }
}

/// Are the first `bits` bits of both equal?
pub fn same_bits(a: &[u8], b: &[u8], bits: usize) -> bool {
    let (whole, rest) = (bits / 8, bits % 8);
    let (Some(x), Some(y)) = (a.get(..bits.div_ceil(8)), b.get(..bits.div_ceil(8))) else {
        return false;
    };
    x[..whole] == y[..whole] && (rest == 0 || (x[whole] ^ y[whole]) >> (8 - rest) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_single_bits() {
        assert!(same_bits(&[0xff, 0xa0], &[0xff, 0xbf, 7], 11));
        assert!(!same_bits(&[0xff, 0xa0], &[0xff, 0xbf], 12));
        assert!(!same_bits(&[0xff], &[0xff, 0], 9));
        assert!(same_bits(&[1, 2], &[1, 3], 8));
    }
}
