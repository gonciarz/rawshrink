//! JPEG XL tiles from sensor samples.

use gamut_core::{Dimensions, EncodeImage, Gray16, ImageRef, Rgb16};
use gamut_jxl::{Distance, Effort, JxlEncoder};
use rayon::prelude::*;

use crate::{Result, err, layout::interleaved, raw::Raw};

/// How to compress the sensor data. Without loss, the samples are the same with all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncoderSettings {
    /// How hard the encoder tries, 1 (fast) to 10 (very slow); more isn't always smaller
    pub effort: u8,
    /// Width and height of the tiles in pixels, 128 to 2048 in steps of 16
    pub tile: usize,
}

/// Small files in little time: higher efforts take much longer and gain little
impl Default for EncoderSettings {
    fn default() -> Self {
        Self {
            effort: 5,
            tile: 512,
        }
    }
}

impl EncoderSettings {
    /// Error if a value is out of range
    pub fn check(&self) -> Result<()> {
        self.effort().map(|_| ())
    }

    fn effort(&self) -> Result<Effort> {
        // DNG wants multiples of 16
        if !(128..=2048).contains(&self.tile) || !self.tile.is_multiple_of(16) {
            return err("the tile size must be 128 to 2048 and a multiple of 16");
        }
        match Effort::from_level(self.effort) {
            Some(effort) => Ok(effort),
            None => err("the effort must be 1 to 10"),
        }
    }
}

/// Compressed sensor data, with what the DNG tags have to say about it
pub struct Tiles {
    /// Width and height of every tile; tiles at the right and bottom are padded to it
    pub tile: usize,
    /// RowInterleaveFactor and ColumnInterleaveFactor
    pub interleave: usize,
    /// JXLDistance, 0 without loss
    pub distance: f32,
    pub data: Vec<Vec<u8>>,
}

impl Tiles {
    /// Take each tile from whichever is smaller
    pub fn keep_smaller(&mut self, other: Self) {
        for (a, b) in self.data.iter_mut().zip(other.data) {
            if b.len() < a.len() {
                *a = b;
            }
        }
    }
}

/// A mosaic is stored as pictures of one color each, four for 2x2, which compress better.
/// Other sensor data stays as it is.
fn interleave_factor(raw: &Raw) -> usize {
    match raw.cfa[..] {
        [n @ (2 | 6), m, ..]
            if n == m && raw.channels == 1 && raw.width.min(raw.height) >= n as usize =>
        {
            n as usize
        }
        _ => 1,
    }
}

/// Compress the sensor data without loss
pub fn lossless(raw: &Raw, settings: EncoderSettings) -> Result<Tiles> {
    encode(raw, JxlEncoder::lossless(), 0.0, settings)
}

/// Compress the sensor data with loss. The encoder expects values as for a screen, not linear ones.
pub fn lossy(raw: &Raw, distance: f32, settings: EncoderSettings) -> Result<Tiles> {
    let encoder = JxlEncoder::lossy(Distance::new(distance)?);
    encode(raw, encoder, distance, settings)
}

fn encode(
    raw: &Raw,
    encoder: JxlEncoder,
    distance: f32,
    settings: EncoderSettings,
) -> Result<Tiles> {
    let (effort, size) = (settings.effort()?, settings.tile);
    let (w, h, ch) = (raw.width, raw.height, raw.channels);
    if w == 0 || h == 0 || raw.samples.len() != w * h * ch {
        return err("sensor data does not match its size");
    }
    if ch != 1 && ch != 3 {
        return err(format!("{ch} channels are not supported"));
    }
    let factor = interleave_factor(raw);
    let (rows, cols) = (interleaved(h, factor)?, interleaved(w, factor)?);
    let encoder = encoder.with_effort(effort);
    let dimensions = Dimensions::new(size as u32, size as u32)?;
    let across = w.div_ceil(size);
    let data = (0..across * h.div_ceil(size))
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (i % across * size, i / across * size);
            let mut tile = Vec::with_capacity(size * size * ch);
            for y in y0..y0 + size {
                let row = rows[y.min(h - 1)] * w;
                for x in x0..x0 + size {
                    let at = (row + cols[x.min(w - 1)]) * ch;
                    tile.extend_from_slice(&raw.samples[at..at + ch]);
                }
            }
            Ok(if ch == 1 {
                encoder.encode_to_vec(ImageRef::<Gray16>::new(&tile, dimensions)?)?
            } else {
                encoder.encode_to_vec(ImageRef::<Rgb16>::new(&tile, dimensions)?)?
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Tiles {
        tile: size,
        interleave: factor,
        distance,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compare::compare,
        output,
        read::read,
        tiff::{
            tags::*,
            writer::{Dir, Value, write},
        },
    };

    fn sample(width: usize, height: usize, channels: usize, cfa: Vec<u32>) -> Raw {
        // Every color of the mosaic has its own level, so a wrong order shows
        let samples = (0..width * height * channels)
            .map(|i| {
                let (x, y) = (i / channels % width, i / channels / width);
                let level = [100, 2000, 2100, 60000][y % 2 * 2 + x % 2];
                (level + (i * 7919 % 97) + x % 50) as u16
            })
            .collect();
        Raw {
            width,
            height,
            channels,
            bits: 16,
            samples,
            cfa,
            ..Raw::default()
        }
    }

    fn there_and_back(raw: &Raw, le: bool, settings: EncoderSettings) -> (Raw, usize) {
        let tiles = lossless(raw, settings).unwrap();
        let interleave = tiles.interleave;
        let mut d = Dir::default();
        output::raw_tags(raw, tiles, &mut d);
        if let [a, b, ref pattern @ ..] = raw.cfa[..] {
            d.set(CFA_REPEAT, Value::Short(vec![a as u16, b as u16]));
            let pattern = pattern.iter().map(|v| *v as u8).collect();
            d.set(CFA_PATTERN, Value::Bytes(1, pattern));
        }
        let file = write(&d, le).unwrap();
        (read(&file, false).unwrap(), interleave)
    }

    #[test]
    fn mosaic_comes_back_identical() {
        // Odd sizes, more than one tile, both byte orders, all four Bayer orders
        for (w, h, le, cfa) in [
            (1100, 1030, false, [2, 2, 0, 1, 1, 2]),
            (1027, 513, true, [2, 2, 1, 0, 2, 1]),
            (3, 5, true, [2, 2, 2, 1, 1, 0]),
            (2, 2, false, [2, 2, 1, 2, 0, 1]),
        ] {
            let raw = sample(w, h, 1, cfa.to_vec());
            let (back, factor) = there_and_back(&raw, le, EncoderSettings::default());
            assert_eq!(factor, 2);
            assert!(!back.lossy);
            assert!(compare(&raw, &back).identical(), "{w}x{h}");
            assert_eq!(raw.sha256(), back.sha256());
        }
    }

    #[test]
    fn colors_are_separated() {
        let raw = sample(8, 6, 1, vec![2, 2, 0, 1, 1, 2]);
        let (rows, cols) = (interleaved(6, 2).unwrap(), interleaved(8, 2).unwrap());
        for y in 0..6 {
            for x in 0..8 {
                let v = raw.samples[rows[y] * 8 + cols[x]];
                let level = [100, 2000, 2100, 60000][y / 3 * 2 + x / 4];
                assert!((level..level + 150).contains(&v));
            }
        }
    }

    #[test]
    fn xtrans_comes_back_identical() {
        let xtrans = sample(607, 515, 1, [vec![6, 6], vec![1; 36]].concat());
        let (back, factor) = there_and_back(&xtrans, true, EncoderSettings::default());
        assert_eq!(factor, 6);
        assert!(compare(&xtrans, &back).identical());
    }

    #[test]
    fn other_data_is_not_split() {
        let rgb = sample(1030, 40, 3, vec![]);
        let (back, factor) = there_and_back(&rgb, true, EncoderSettings::default());
        assert_eq!(factor, 1);
        assert!(compare(&rgb, &back).identical());
        let other = sample(60, 60, 1, [vec![2, 4], vec![1; 8]].concat());
        let (back, factor) = there_and_back(&other, true, EncoderSettings::default());
        assert_eq!(factor, 1);
        assert!(compare(&other, &back).identical());
    }

    #[test]
    fn every_setting_gives_the_same_samples() {
        let raw = sample(300, 140, 1, vec![2, 2, 0, 1, 1, 2]);
        let settings = |effort, tile| EncoderSettings { effort, tile };
        for s in (1..=10)
            .map(|effort| settings(effort, 128))
            .chain([settings(1, 144), settings(1, 2048)])
        {
            let (back, _) = there_and_back(&raw, true, s);
            assert!(compare(&raw, &back).identical(), "{s:?}");
        }
    }

    #[test]
    fn wrong_settings_are_errors() {
        for (effort, tile) in [(0, 512), (11, 512), (7, 0), (7, 112), (7, 500), (7, 2064)] {
            assert!(EncoderSettings { effort, tile }.check().is_err());
        }
        assert!(EncoderSettings::default().check().is_ok());
    }
}
