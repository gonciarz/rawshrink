//! How a frame is split into strips or tiles, and how their samples get back into place.

use std::ops::Range;

use crate::{Result, err, raw::Proof};

/// Width, height and samples per pixel of a frame or a part of it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
}

impl Shape {
    pub fn samples(self) -> usize {
        self.width * self.height * self.channels
    }
}

/// One decoded strip or tile
pub struct Block {
    /// Samples per row, all channels together
    pub row: usize,
    pub height: usize,
    pub samples: Vec<u16>,
    pub proof: Proof,
    /// The samples depend on the decoder
    pub lossy: bool,
    /// The part of the coded data that `Codec::encode` gives again
    pub coded: Range<usize>,
}

impl Block {
    pub fn new(row: usize, height: usize, samples: Vec<u16>) -> Self {
        Self {
            row,
            height,
            samples,
            proof: Proof::None,
            lossy: false,
            coded: 0..0,
        }
    }
}

/// Strips are tiles as wide as the frame
pub struct Layout {
    pub frame: Shape,
    /// Size of every tile; those at the right and bottom may reach beyond the frame
    pub tile: Shape,
    /// Where the coded tiles are in the file, row by row
    pub parts: Vec<Range<usize>>,
    /// Position in the frame of each stored row and column
    rows: Vec<usize>,
    columns: Vec<usize>,
}

impl Layout {
    /// `interleave`: factors for rows and columns, 1 if they are stored in order
    pub fn new(
        frame: Shape,
        tile: Shape,
        parts: Vec<Range<usize>>,
        interleave: (usize, usize),
    ) -> Result<Self> {
        if tile.width == 0
            || tile.height == 0
            || parts.len() != frame.width.div_ceil(tile.width) * frame.height.div_ceil(tile.height)
        {
            return err("raw image has an inconsistent tile layout");
        }
        Ok(Self {
            frame,
            tile,
            parts,
            rows: interleaved(frame.height, interleave.0)?,
            columns: interleaved(frame.width, interleave.1)?,
        })
    }

    /// Length of all parts together
    pub fn bytes(&self) -> usize {
        self.parts.iter().map(Range::len).sum()
    }

    /// Strips whose rows hold more samples than the file says
    pub fn widened(mut self, width: usize) -> Self {
        if self.tile.width == self.frame.width && width > self.frame.width {
            self.frame.width = width;
            self.tile.width = width;
            self.columns = (0..width).collect();
        }
        self
    }

    /// Uncompressed strips without gaps are the same as a single one. `row`: bytes per row
    pub fn joined(mut self, row: usize) -> Self {
        let strips = self.tile.width == self.frame.width;
        let follow =
            |p: &[Range<usize>]| p[0].end == p[1].start && p[0].len() == self.tile.height * row;
        if strips
            && self.parts.windows(2).all(follow)
            && let Some(end) = self.parts.last().map(|p| p.end)
        {
            self.parts.truncate(1);
            self.parts[0].end = end;
            self.tile = self.frame;
        }
        self
    }

    /// Put the decoded tiles together
    pub fn assemble(&self, blocks: Vec<Block>) -> Result<Vec<u16>> {
        let (frame, tile, ch) = (self.frame, self.tile, self.frame.channels);
        let across = frame.width.div_ceil(tile.width);
        let mut out = vec![0; frame.samples()];
        for (i, block) in blocks.iter().enumerate() {
            let (left, top) = (i % across * tile.width, i / across * tile.height);
            let width = tile.width.min(frame.width - left);
            let height = tile.height.min(frame.height - top);
            // A lossless JPEG may shape its rows differently, the sample order counts
            let stride = if block.row >= width * ch && block.height >= height {
                block.row
            } else {
                tile.width * ch
            };
            if block.samples.len() < stride * (height - 1) + width * ch {
                return err("a tile holds fewer samples than it should");
            }
            for y in 0..height {
                let row = self.rows[top + y] * frame.width;
                for x in 0..width {
                    let (from, to) = (y * stride + x * ch, (row + self.columns[left + x]) * ch);
                    out[to..to + ch].copy_from_slice(&block.samples[from..from + ch]);
                }
            }
        }
        Ok(out)
    }
}

/// Position in the picture of each stored row (or column)
pub fn interleaved(size: usize, factor: usize) -> Result<Vec<usize>> {
    if factor == 0 || factor > size {
        return err("invalid interleave factor");
    }
    Ok((0..factor)
        .flat_map(|f| (f..size).step_by(factor))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleave_covers_odd_sizes() {
        assert_eq!(interleaved(5, 2).unwrap(), [0, 2, 4, 1, 3]);
        assert_eq!(interleaved(3, 1).unwrap(), [0, 1, 2]);
        assert!(interleaved(3, 0).is_err() && interleaved(3, 4).is_err());
    }

    #[test]
    fn strips_without_gaps_are_joined() {
        let shape = |height| Shape {
            width: 4,
            height,
            channels: 1,
        };
        let parts = |parts: [Range<usize>; 3]| {
            let layout = Layout::new(shape(5), shape(2), parts.into(), (1, 1));
            layout.unwrap().joined(8).parts
        };
        let joined = parts([10..26, 26..42, 42..50]);
        assert_eq!((joined.len(), &joined[0]), (1, &(10..50)));
        // A gap, another order, a strip that is too short
        assert_eq!(parts([10..26, 28..44, 44..52]).len(), 3);
        assert_eq!(parts([26..42, 10..26, 42..50]).len(), 3);
        assert_eq!(parts([10..25, 25..42, 42..50]).len(), 3);
    }

    #[test]
    fn tiles_reach_beyond_the_frame() {
        let shape = |width, height| Shape {
            width,
            height,
            channels: 1,
        };
        let layout = |n| Layout::new(shape(3, 3), shape(2, 2), vec![0..1; n], (1, 1));
        assert!(layout(3).is_err());
        // Each tile holds its own number, 9 outside of the frame
        let tiles = [[0, 0, 0, 0], [1, 9, 1, 9], [2, 2, 9, 9], [3, 9, 9, 9]];
        let blocks = tiles.map(|t| Block::new(2, 2, t.to_vec()));
        let out = layout(4).unwrap().assemble(blocks.into()).unwrap();
        assert_eq!(out, [0, 0, 1, 0, 0, 1, 2, 2, 3]);
    }
}
