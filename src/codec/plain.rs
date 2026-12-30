//! Uncompressed sensor data: numbers of 16 bits, or packed without gaps between them.

use rayon::prelude::*;

use crate::{
    Result, err,
    layout::{Block, Shape},
    raw::Proof,
};

/// Order of the bits in the file
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// 16 bits for each sample, low or high byte first
    Words { le: bool },
    /// Packed, each byte filled from its highest bit: TIFF, DNG, older Nikons
    HighFirst,
    /// Packed, each byte filled from its lowest bit: newer Nikons
    LowFirst,
    /// Like `HighFirst`, but the four bytes of each group are stored in reversed order: newer Coolpix
    HighFirstSwapped,
    /// Like `HighFirst`, with an empty byte after every ten samples of 12 bits: D100
    Tens,
}

#[derive(Clone, Copy, Debug)]
pub struct Packing {
    order: Order,
    bits: u32,
    /// All even rows come first, then all odd ones. Only for a frame in one part
    fields: bool,
    /// Samples per row, all channels together
    pub samples: usize,
    /// Bytes per row, with the filler at its end
    pub row: usize,
}

impl Packing {
    /// `samples`: per row, all channels together. No filler, but every row begins with a new byte.
    pub fn new(order: Order, bits: u32, samples: usize) -> Result<Self> {
        if !(8..=16).contains(&bits) || samples == 0 {
            return err(format!(
                "uncompressed data with {bits} bits is not supported"
            ));
        }
        if order == Order::Tens && (bits != 12 || !samples.is_multiple_of(10)) {
            return err("groups of ten samples need 12 bits and full groups");
        }
        let row = match order {
            Order::Words { .. } => samples * 2,
            Order::Tens => samples / 10 * 16,
            Order::HighFirstSwapped => (samples * bits as usize).div_ceil(8).next_multiple_of(4),
            _ => (samples * bits as usize).div_ceil(8),
        };
        Ok(Self {
            order,
            bits,
            fields: false,
            samples,
            row,
        })
    }

    /// The same with the even rows before the odd ones
    pub fn in_fields(self) -> Self {
        Self {
            fields: true,
            ..self
        }
    }

    /// Where row `y` of `rows` is stored
    fn stored(&self, y: usize, rows: usize) -> usize {
        match self.fields {
            true => y / 2 + y % 2 * rows.div_ceil(2),
            false => y,
        }
    }

    /// The same with a longer row
    pub fn with_row(self, row: usize) -> Self {
        Self {
            row: row.max(self.row),
            ..self
        }
    }

    /// The last strip of a frame may have fewer rows than `shape`
    pub fn decode(&self, coded: &[u8], shape: Shape, prove: bool) -> Result<Block> {
        let width = shape.width * shape.channels;
        let rows = shape.height.min(coded.len() / self.row);
        let used = &coded[..rows * self.row];
        let mut samples = vec![0; rows * width];
        samples
            .par_chunks_mut(width)
            .enumerate()
            .for_each(|(y, out)| {
                let at = self.stored(y, rows) * self.row;
                self.unpack(&used[at..at + self.row], out);
            });
        if samples.iter().any(|s| u32::from(*s) >> self.bits != 0) {
            return err("the sensor data is damaged: values beyond its bits");
        }
        let mut block = Block::new(width, rows, samples);
        block.coded = 0..used.len();
        if prove {
            // Fails if the filler is not zero
            block.proof = Proof::of(true, self.encode(shape, &block.samples) == used);
        }
        Ok(block)
    }

    pub fn encode(&self, shape: Shape, samples: &[u16]) -> Vec<u8> {
        let width = shape.width * shape.channels;
        let rows = samples.len().div_ceil(width);
        let mut order: Vec<usize> = (0..rows).collect();
        order.sort_by_key(|y| self.stored(*y, rows));
        let mut out = vec![0; rows * self.row];
        out.par_chunks_mut(self.row)
            .zip(order)
            .for_each(|(row, y)| {
                let end = samples.len().min((y + 1) * width);
                self.pack(&samples[y * width..end], row);
            });
        out
    }

    fn high_first(&self) -> Self {
        Self {
            order: Order::HighFirst,
            ..*self
        }
    }

    fn unpack(&self, row: &[u8], out: &mut [u16]) {
        let (mut store, mut have) = (0u32, 0);
        let mut bytes = row.iter().map(|b| u32::from(*b));
        let mask = (1 << self.bits) - 1;
        match self.order {
            Order::Words { le } => {
                for (s, b) in out.iter_mut().zip(row.as_chunks().0) {
                    *s = match le {
                        true => u16::from_le_bytes(*b),
                        false => u16::from_be_bytes(*b),
                    };
                }
            }
            Order::HighFirst => {
                for s in out {
                    while have < self.bits {
                        store = store << 8 | bytes.next().unwrap_or(0);
                        have += 8;
                    }
                    have -= self.bits;
                    *s = (store >> have & mask) as u16;
                }
            }
            Order::LowFirst => {
                for s in out {
                    while have < self.bits {
                        store |= bytes.next().unwrap_or(0) << have;
                        have += 8;
                    }
                    *s = (store & mask) as u16;
                    store >>= self.bits;
                    have -= self.bits;
                }
            }
            Order::HighFirstSwapped => {
                let mut row = row.to_vec();
                row.chunks_mut(4).for_each(<[u8]>::reverse);
                self.high_first().unpack(&row, out);
            }
            Order::Tens => {
                for (out, group) in out.chunks_mut(10).zip(row.chunks(16)) {
                    self.high_first().unpack(group, out);
                }
            }
        }
    }

    fn pack(&self, samples: &[u16], row: &mut [u8]) {
        let (mut store, mut have) = (0u32, 0);
        let mut bytes = row.iter_mut();
        let mut put = |b: u32| {
            if let Some(byte) = bytes.next() {
                *byte = b as u8;
            }
        };
        match self.order {
            Order::Words { le } => {
                for s in samples {
                    let b = match le {
                        true => s.to_le_bytes(),
                        false => s.to_be_bytes(),
                    };
                    b.into_iter().for_each(|b| put(b.into()));
                }
            }
            Order::HighFirst => {
                for s in samples {
                    store = store << self.bits | u32::from(*s);
                    have += self.bits;
                    while have >= 8 {
                        have -= 8;
                        put(store >> have);
                    }
                }
                if have > 0 {
                    put(store << (8 - have));
                }
            }
            Order::LowFirst => {
                for s in samples {
                    store |= u32::from(*s) << have;
                    have += self.bits;
                    while have >= 8 {
                        put(store);
                        store >>= 8;
                        have -= 8;
                    }
                }
                if have > 0 {
                    put(store);
                }
            }
            Order::HighFirstSwapped => {
                self.high_first().pack(samples, row);
                row.chunks_mut(4).for_each(<[u8]>::reverse);
            }
            Order::Tens => {
                for (samples, group) in samples.chunks(10).zip(row.chunks_mut(16)) {
                    self.high_first().pack(samples, group);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDERS: [Order; 5] = [
        Order::Words { le: true },
        Order::Words { le: false },
        Order::HighFirst,
        Order::LowFirst,
        Order::HighFirstSwapped,
    ];

    fn shape(width: usize, height: usize) -> Shape {
        Shape {
            width,
            height,
            channels: 1,
        }
    }

    #[test]
    fn order_of_the_bits() {
        for (order, bytes) in [
            (Order::HighFirst, vec![0xab, 0xc1, 0x23]),
            (Order::LowFirst, vec![0xbc, 0x3a, 0x12]),
            (Order::Words { le: true }, vec![0xbc, 0x0a, 0x23, 0x01]),
            (Order::Words { le: false }, vec![0x0a, 0xbc, 0x01, 0x23]),
        ] {
            let p = Packing::new(order, 12, 2).unwrap();
            assert_eq!(p.encode(shape(2, 1), &[0xabc, 0x123]), bytes);
            let block = p.decode(&bytes, shape(2, 1), true).unwrap();
            assert_eq!(block.samples, [0xabc, 0x123]);
        }
    }

    #[test]
    fn every_packing_comes_back() {
        for (order, bits) in ORDERS
            .into_iter()
            .flat_map(|o| (8..=16).map(move |b| (o, b)))
        {
            let shape = shape(37, 5);
            let samples: Vec<u16> = (0..37 * 5u32)
                .map(|i| (i.wrapping_mul(2654435761) >> (32 - bits)) as u16)
                .collect();
            for filler in [0, 4] {
                let p = Packing::new(order, bits, 37).unwrap();
                let p = p.with_row(p.row + filler);
                let mut coded = p.encode(shape, &samples);
                assert_eq!(coded.len(), 5 * p.row);
                coded.extend([7, 7]);
                let block = p.decode(&coded, shape, true).unwrap();
                assert_eq!(block.samples, samples, "{order:?} {bits}");
                assert_eq!(block.proof, Proof::ReencodedIdentical);
                assert_eq!(block.coded.end, 5 * p.row);
                if filler > 0 {
                    // Something in the filler would be lost
                    coded[p.row - 1] = 1;
                    let block = p.decode(&coded, shape, true).unwrap();
                    assert_eq!(block.proof, Proof::ReencodedDifferent);
                }
            }
        }
    }

    #[test]
    fn orders_of_compact_cameras() {
        let p = Packing::new(Order::HighFirstSwapped, 12, 8).unwrap();
        let samples = [0x012, 0x345, 0x678, 0x9ab, 0xcde, 0xf01, 0x234, 0x567];
        // In the usual order: 01 23 45 67, 89 ab cd ef, 01 23 45 67
        let coded = [
            0x67, 0x45, 0x23, 0x01, 0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01,
        ];
        assert_eq!(p.encode(shape(8, 1), &samples), coded);
        let block = p.decode(&coded, shape(8, 1), true).unwrap();
        assert_eq!(block.samples, samples);

        // Five rows: 0, 2, 4, then 1, 3
        let p = Packing::new(Order::HighFirst, 8, 1).unwrap().in_fields();
        let block = p.decode(&[0, 2, 4, 1, 3], shape(1, 5), true).unwrap();
        assert_eq!(block.samples, [0, 1, 2, 3, 4]);
        assert_eq!(block.proof, Proof::ReencodedIdentical);
    }

    #[test]
    fn empty_byte_after_ten_samples() {
        let p = Packing::new(Order::Tens, 12, 20).unwrap();
        let samples: Vec<u16> = (0..60).map(|i| i * 67).collect();
        let mut coded = p.encode(shape(20, 3), &samples);
        assert_eq!(coded.len(), 3 * 32);
        assert!(coded.chunks(16).all(|g| g[15] == 0));
        let block = p.decode(&coded, shape(20, 3), true).unwrap();
        assert_eq!(block.samples, samples);
        assert_eq!(block.proof, Proof::ReencodedIdentical);
        coded[47] = 1;
        let block = p.decode(&coded, shape(20, 3), true).unwrap();
        assert_eq!(block.proof, Proof::ReencodedDifferent);
        assert!(Packing::new(Order::Tens, 12, 34).is_err());
        assert!(Packing::new(Order::Tens, 14, 20).is_err());
    }

    #[test]
    fn too_large_values_are_damage() {
        let p = Packing::new(Order::Words { le: true }, 14, 1).unwrap();
        assert!(p.decode(&[0xff, 0x3f], shape(1, 1), true).is_ok());
        assert!(p.decode(&[0, 0x40], shape(1, 1), true).is_err());
        assert!(Packing::new(Order::HighFirst, 24, 1).is_err());
    }
}
