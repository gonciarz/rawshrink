//! Canon CR2: one lossless JPEG that holds the frame in upright slices, the left one first.

use super::ljpeg;
use crate::{
    Result, err,
    layout::{Block, Shape},
};

/// Widths of the slices in samples; a frame that isn't cut has one
pub struct Slices(pub Vec<usize>);

impl Slices {
    /// Position in the frame of each run of samples, in the order of the JPEG
    fn runs(&self, shape: Shape) -> Result<impl Iterator<Item = std::ops::Range<usize>>> {
        let (row, height) = (shape.width * shape.channels, shape.height);
        if self.0.iter().sum::<usize>() != row || self.0.contains(&0) {
            return err("the slices of the CR2 don't fit its width");
        }
        let lefts = self.0.iter().scan(0, |left, width| {
            *left += width;
            Some((*left - width, *width))
        });
        Ok(lefts.flat_map(move |(left, width)| {
            (0..height).map(move |y| y * row + left..y * row + left + width)
        }))
    }

    pub fn decode(&self, coded: &[u8], shape: Shape, prove: bool) -> Result<Block> {
        let mut block = ljpeg::decode(coded, prove)?;
        let mut samples = vec![0; shape.samples()];
        if block.samples.len() != samples.len() {
            return err("the CR2 holds another number of samples than its frame has");
        }
        let mut rest = &block.samples[..];
        for run in self.runs(shape)? {
            let (now, later) = rest.split_at(run.len());
            samples[run].copy_from_slice(now);
            rest = later;
        }
        block.samples = samples;
        (block.row, block.height) = (shape.width * shape.channels, shape.height);
        Ok(block)
    }

    pub fn encode(&self, original: &[u8], shape: Shape, samples: &[u16]) -> Result<Vec<u8>> {
        if samples.len() != shape.samples() {
            return err("sensor data does not match its size");
        }
        let mut stream = Vec::with_capacity(samples.len());
        for run in self.runs(shape)? {
            stream.extend_from_slice(&samples[run]);
        }
        ljpeg::encode(original, &stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::Proof;

    #[test]
    fn slices_come_back() {
        let shape = Shape {
            width: 10,
            height: 6,
            channels: 1,
        };
        let frame: Vec<u16> = (0..60).map(|i| 500 + i * 37 % 91).collect();
        let slices = Slices(vec![4, 4, 2]);
        let stream: Vec<u16> = slices
            .runs(shape)
            .unwrap()
            .flatten()
            .map(|i| frame[i])
            .collect();
        assert_eq!(stream[4], frame[10]);
        let coded = ljpeg::tests::stream(2, 5, 6, 1, 6, &stream);
        let block = slices.decode(&coded, shape, true).unwrap();
        assert_eq!(block.samples, frame);
        assert_eq!(block.proof, Proof::ReencodedIdentical);
        let again = slices.encode(&coded, shape, &frame).unwrap();
        assert_eq!(again, coded[block.coded.clone()]);
        assert!(Slices(vec![4, 4]).decode(&coded, shape, true).is_err());
    }
}
