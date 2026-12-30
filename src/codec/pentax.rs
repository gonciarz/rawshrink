//! Pentax PEF: coded like Nikon's lossless NEF, with a Huffman table that is in the file.

use super::{
    nikon::same_bits,
    nikon_huffman::{self as huffman, HuffEntry, HuffTable},
};
use crate::{
    Result, err,
    layout::{Block, Shape},
    raw::Proof,
};

pub struct Table {
    table: HuffTable,
    bits: u32,
}

impl Table {
    /// Code and length in bits for each number of bits of a difference. Codes start at the highest of 12 bits.
    pub fn new(codes: impl Iterator<Item = (u16, u8)>, bits: u32) -> Result<Self> {
        let mut entries = Vec::new();
        for (symbol, (code, code_len)) in codes.enumerate() {
            if !(1..=12).contains(&code_len) || symbol > 15 || code >> 12 != 0 {
                return err("PEF has a damaged Huffman table");
            }
            entries.push(HuffEntry {
                symbol: symbol as u8,
                code: code >> (12 - code_len),
                code_len,
            });
        }
        // No code may be the start of another one
        let clash = |a: &HuffEntry, b: &HuffEntry| {
            a.code_len <= b.code_len && b.code >> (b.code_len - a.code_len) == a.code
        };
        let twice = |(i, a): (usize, &HuffEntry)| {
            let others = entries.iter().enumerate().filter(|(k, _)| *k != i);
            others.into_iter().any(|(_, b)| clash(a, b))
        };
        if entries.is_empty() || entries.iter().enumerate().any(twice) {
            return err("PEF has a damaged Huffman table");
        }
        Ok(Self {
            table: HuffTable::from_entries(entries),
            bits,
        })
    }

    pub fn decode(&self, coded: &[u8], shape: Shape, prove: bool) -> Result<Block> {
        let (w, h) = (shape.width, shape.height);
        let out = huffman::decode_with(coded, w, h, &self.table, None, [[0; 2]; 2], 0)?;
        if out.bits_consumed > coded.len() * 8 {
            return err("PEF raw data ends before the last pixel");
        }
        if out.pixels.iter().any(|s| u32::from(*s) >> self.bits != 0) {
            return err("PEF raw data is damaged");
        }
        let mut block = Block::new(w, h, out.pixels);
        block.coded = 0..coded.len();
        if prove {
            let again = self.encode(shape, &block.samples)?;
            let same = same_bits(&again, coded, out.bits_consumed);
            block.proof = Proof::of(true, same);
            if same && again != coded {
                // The last byte and what follows it stays with the kept bytes
                block.coded.end = out.bits_consumed / 8;
            }
        }
        Ok(block)
    }

    pub fn encode(&self, shape: Shape, samples: &[u16]) -> Result<Vec<u8>> {
        let (w, h) = (shape.width, shape.height);
        Ok(huffman::encode_with(
            samples,
            w,
            h,
            &self.table,
            None,
            [[0; 2]; 2],
            0,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unary codes: 0, 10, 110, ...
    fn table() -> Table {
        let codes = (0..12u8).map(|n| (0xfff & (0xfff000u32 >> n) as u16, n + 1));
        Table::new(codes, 12).unwrap()
    }

    #[test]
    fn pef_comes_back() {
        let shape = Shape {
            width: 20,
            height: 10,
            channels: 1,
        };
        let samples: Vec<u16> = (0..200u32).map(|i| (300 + i * 7919 % 97) as u16).collect();
        let mut coded = table().encode(shape, &samples).unwrap();
        let block = table().decode(&coded, shape, true).unwrap();
        assert_eq!(block.samples, samples);
        assert_eq!(block.proof, Proof::ReencodedIdentical);
        coded.extend([0, 0, 0]);
        let block = table().decode(&coded, shape, true).unwrap();
        assert_eq!(block.proof, Proof::ReencodedIdentical);
        assert!((3..=4).contains(&(coded.len() - block.coded.end)));
        assert!(table().decode(&coded[..100], shape, true).is_err());
    }

    #[test]
    fn unclear_codes_are_refused() {
        assert!(Table::new([(0, 1), (0, 2)].into_iter(), 12).is_err());
        assert!(Table::new([(0, 13)].into_iter(), 12).is_err());
    }
}
