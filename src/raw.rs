//! The common form of all formats: one frame of sensor samples as the file stores them.

use std::ops::Range;

use sha2::{Digest, Sha256};

/// How far decoding was shown to be free of loss
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Proof {
    /// Encoding the samples again gave the compressed bytes of the file
    ReencodedIdentical,
    /// Encoding them again gave other bytes
    ReencodedDifferent,
    /// Not asked for, or not possible for this compression
    #[default]
    None,
}

impl Proof {
    pub(crate) fn of(asked: bool, identical: bool) -> Self {
        match (asked, identical) {
            (false, _) => Self::None,
            (_, true) => Self::ReencodedIdentical,
            (_, false) => Self::ReencodedDifferent,
        }
    }
}

/// Samples as stored in the file: before linearization, black level or crop,
/// with masked borders, row by row, channels interleaved
#[derive(Default)]
pub struct Raw {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    /// Bits per sample according to the file
    pub bits: u32,
    pub samples: Vec<u16>,
    pub compression: &'static str,
    /// The samples may depend on the decoder (lossy JPEG XL)
    pub lossy: bool,
    /// The camera rounded the values before it stored them. They are read exactly as stored.
    pub rounded: bool,
    pub proof: Proof,
    /// Color of each position of the mosaic, with its size; empty if there is none
    pub cfa: Vec<u32>,
    pub linearization: Vec<u32>,
    /// White level of each channel after linearization; empty if the file isn't a DNG
    pub white: Vec<u32>,
    /// Where the file has the coded data that encoding gives again, for each strip or tile
    pub(crate) coded: Vec<Range<usize>>,
}

impl Raw {
    /// SHA-256 of all samples as unsigned 16-bit little-endian numbers
    pub fn sha256(&self) -> String {
        self.digest().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The value a stored sample stands for: through the linearization table, if there is one
    pub fn linear(&self, sample: u16) -> u16 {
        let last = self.linearization.len().saturating_sub(1);
        match self.linearization.get(usize::from(sample).min(last)) {
            Some(v) => (*v).min(65535) as u16,
            None => sample,
        }
    }

    /// The same frame with all samples linear, to compare files with different tables
    pub(crate) fn into_linear(mut self) -> Self {
        if !self.linearization.is_empty() {
            self.samples = self.samples.iter().map(|s| self.linear(*s)).collect();
            self.linearization.clear();
        }
        self
    }

    /// Linear samples with other white levels: `lossy` gives each color its own
    pub(crate) fn with_white(mut self, white: &[u32]) -> Self {
        let usable = white.len() == self.channels && self.white.len() == self.channels;
        if usable && self.white != white && !self.white.contains(&0) {
            let pairs = white.iter().zip(&self.white);
            let factors: Vec<f64> = pairs.map(|(a, b)| f64::from(*a) / f64::from(*b)).collect();
            for pixel in self.samples.chunks_exact_mut(factors.len()) {
                for (s, f) in pixel.iter_mut().zip(&factors) {
                    *s = (f64::from(*s) * f).round().min(65535.0) as u16;
                }
            }
            self.white = white.to_vec();
        }
        self
    }

    pub(crate) fn digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        self.for_bytes(|b| hash.update(b));
        hash.finalize().into()
    }

    /// The exact bytes the checksum covers
    pub fn for_bytes(&self, mut f: impl FnMut(&[u8])) {
        for chunk in self.samples.chunks(1 << 16) {
            f(&chunk
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<u8>>());
        }
    }
}
