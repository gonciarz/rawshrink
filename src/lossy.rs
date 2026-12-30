//! A small DNG with lossy JPEG XL sensor data. It can't be turned back into the original.
//!
//! The samples go through a square root curve before they are encoded, because noise grows with
//! the square root of the light: so the loss is as far below the noise in dark parts as in bright
//! ones. The way back is in the file as LinearizationTable, which raw programs apply on their own.
//!
//! JPEG XL works best if equal numbers in red, green and blue mean grey. Pictures with three colors per
//! pixel are therefore scaled to the photo's white balance; the white level of each color undoes that.
//!
//! The sealed block keeps the original's metadata and two checksums, see docs/CHECKSUM.md.

use sha2::{Digest, Sha256};

use crate::{
    Result,
    container::{self, Container},
    err, opcodes, original, output, preview,
    raw::{Proof, Raw},
    read::{read, read_only_frame},
    sealed::{Cut, Kind, Sealed},
    shrunk,
    tiff::{
        tags::*,
        writer::{DngTags, Value},
    },
    tiles::{self, EncoderSettings},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Quality, 0.01 to 25: smaller is better and gives larger files
    pub distance: f32,
    pub encoder: EncoderSettings,
}

/// Hardly visible loss
impl Default for Settings {
    fn default() -> Self {
        Self {
            distance: 0.5,
            encoder: EncoderSettings::default(),
        }
    }
}

impl Settings {
    /// Error if a value is out of range
    pub fn check(&self) -> Result<()> {
        if !(0.01..=25.0).contains(&self.distance) {
            return err("the distance must be 0.01 to 25");
        }
        self.encoder.check()
    }
}

pub struct Shrunk {
    pub file: Vec<u8>,
    /// Average (rms) error of the samples as a share of the white level
    pub error: f64,
}

/// Shrink an original, or a file shrunk without loss. The result has been decoded once and compared with
/// the input before it is returned.
pub fn shrink(data: &[u8], file_name: &str, settings: Settings) -> Result<Shrunk> {
    settings.check()?;
    let original = container::open(data)?;
    let raw = read_only_frame(data, &*original, true)?;
    if raw.lossy {
        return err("the sensor data is lossy already, a second loss is not wanted");
    }
    if raw.proof == Proof::ReencodedDifferent {
        return err("reading the sensor data is not proven to be exact");
    }
    let mut tags = original.dng_tags(&raw)?;
    let marks = opcodes::take_marks(&mut tags)?;
    // It names the original's data, and these are others
    tags.main.remove(RAW_DATA_UNIQUE_ID);
    let (picture, trailer, mut sealed) = if shrunk::is_shrunk(data)? {
        shrunk::check_tags(data)?;
        let picture = shrunk::preview(data)?;
        let mut sealed = shrunk::kept(data)?;
        if raw.digest() != sealed.samples_sha256 {
            return err("the sensor data does not have the checksum of the original");
        }
        let trailer = shrunk::trailer(data)?;
        sealed.cuts.iter_mut().for_each(|c| c.kind = Kind::Gone);
        (picture, trailer, sealed)
    } else {
        tags.main.ascii(ORIGINAL_FILE_NAME, file_name);
        // Empty if the codec doesn't say where its data ends
        let coded = raw.coded.iter().filter(|c| !c.is_empty());
        let end = coded.map(|c| c.end).max().unwrap_or(0);
        let trailer = output::trailer(data, end).to_vec();
        let (picture, mut cuts) = original::previews(data, &*original)?;
        cuts.extend(sensor_cuts(&raw, &*original)?);
        cuts.iter_mut().for_each(|c| original::lose(data, c));
        let sealed = Sealed::new(data, file_name, raw.digest(), cuts)?;
        if sealed.frame() != original::without_cuts(data, &sealed) {
            return err("the original metadata could not be kept");
        }
        (picture, trailer, sealed)
    };

    // Only now: the sealed checksum is that of the original's samples
    let mut raw = raw;
    let area = tags.raw.ints(ACTIVE_AREA, tags.le).unwrap_or_default();
    let origin = match area[..] {
        [top, left, ..] => (top as usize, left as usize),
        _ => (0, 0),
    };
    for mark in marks {
        opcodes::fill(&mut raw, mark, origin)?;
    }

    let mut white = white_levels(&mut tags, &raw);
    let raw = match gains(&tags, &raw) {
        Some(gains) => {
            let scaled = scaled(raw, &mut white, &gains);
            tags.raw.set(WHITE_LEVEL, Value::Long(white.clone()));
            scaled
        }
        None => raw,
    };
    let curve = Curve::new(&raw, white);
    let curved = curve.apply(&raw);
    let table = curve.back.clone();
    tags.raw.set(LINEARIZATION_TABLE, Value::Short(table));
    let (tiles, preview) = rayon::join(
        || tiles::lossy(&curved, settings.distance, settings.encoder),
        || output::in_jxl(picture.as_ref(), preview::SMALL),
    );
    let tiles = tiles?;
    sealed.compressed_sha256 = Some(digest(tiles.data.iter().map(Vec::as_slice)));
    let mut file = output::build(tags, &curved, tiles, preview?, &mut sealed)?;
    file.extend_from_slice(&trailer);
    let kept = shrunk::kept(&file)?;
    if kept != sealed || Some(compressed(&file)?) != sealed.compressed_sha256 {
        return err("checking the new file failed: its checksums or original metadata are damaged");
    }
    let error = verify(&raw, &curve, &file, settings.distance)?;
    Ok(Shrunk { file, error })
}

/// Where the original has its sensor data. Unused bytes behind it are kept if the codec says where it ends.
fn sensor_cuts(raw: &Raw, original: &dyn Container) -> Result<Vec<Cut>> {
    let parts = original.sensor(0)?.layout.parts;
    let ranges = raw.coded.iter().zip(&parts);
    Ok(ranges
        .map(|(coded, part)| if coded.is_empty() { part } else { coded })
        .map(|range| Cut {
            kind: Kind::Sensor,
            adobe_rgb: false,
            at: range.start,
            len: range.len(),
            width: raw.width as u32,
            height: raw.height as u32,
        })
        .collect())
}

/// SHA-256 of all compressed tiles, one after another
fn digest<'a>(tiles: impl Iterator<Item = &'a [u8]>) -> [u8; 32] {
    let mut hash = Sha256::new();
    tiles.for_each(|t| hash.update(t));
    hash.finalize().into()
}

fn compressed(file: &[u8]) -> Result<[u8; 32]> {
    let parts = container::open(file)?.sensor(0)?.layout.parts;
    let tiles = parts.iter().map(|p| file.get(p.clone()));
    match tiles.collect::<Option<Vec<_>>>() {
        Some(tiles) => Ok(digest(tiles.into_iter())),
        None => err("file is cut short: sensor data is missing"),
    }
}

/// What a lossy file says about its sensor data
pub struct Checksums {
    /// SHA-256 of the compressed sensor data as it is now
    pub compressed: String,
    /// Whether that is still what `shrink` wrote; `None` if the file doesn't say
    pub unchanged: Option<bool>,
    /// The checksum of the original's sensor data
    pub original: Option<String>,
}

/// The checksums of a lossy file. No sensor data is decoded.
pub fn checksums(file: &[u8]) -> Result<Checksums> {
    let hex = |sum: &[u8; 32]| sum.iter().map(|b| format!("{b:02x}")).collect();
    let now = compressed(file)?;
    let sealed = match shrunk::is_shrunk(file)? {
        true => Some(shrunk::kept(file)?),
        false => None,
    };
    let first = sealed.as_ref().and_then(|s| s.compressed_sha256);
    Ok(Checksums {
        compressed: hex(&now),
        unchanged: first.map(|f| f == now),
        original: sealed.map(|s| hex(&s.samples_sha256)),
    })
}

/// The white level of each channel after linearization; added to the tags if they have none
fn white_levels(tags: &mut DngTags, raw: &Raw) -> Vec<u32> {
    let mut levels = tags.raw.ints(WHITE_LEVEL, tags.le).unwrap_or_default();
    if levels.is_empty() || levels.contains(&0) {
        levels = vec![(1 << raw.bits) - 1; raw.channels];
        tags.raw.set(WHITE_LEVEL, Value::Long(levels.clone()));
    }
    levels.resize(raw.channels, levels[levels.len() - 1]);
    levels
}

/// Factors that make a grey object grey, if the picture has three colors per pixel and starts at 0
fn gains(tags: &DngTags, raw: &Raw) -> Option<[f64; 3]> {
    let black = tags.raw.numbers(BLACK_LEVEL, tags.le);
    let has = |tag| tags.raw.tags().contains(&tag);
    // An unreadable black level counts as one
    let starts_at_0 = match black {
        Some(levels) => levels.iter().all(|v| *v == 0.0),
        None => !has(BLACK_LEVEL),
    };
    if raw.channels != 3 || !starts_at_0 || has(BLACK_LEVEL_DELTA_H) || has(BLACK_LEVEL_DELTA_V) {
        return None;
    }
    let neutral = tags.main.numbers(AS_SHOT_NEUTRAL, tags.le)?;
    let neutral: [f64; 3] = neutral.try_into().ok()?;
    let sane = neutral.iter().all(|n| (0.05..=20.0).contains(n));
    (sane && neutral != [neutral[0]; 3]).then(|| neutral.map(|n| 1.0 / n))
}

/// Linear samples with a factor for each color. All get as large as 16 bits allow, so that rounding does
/// no harm. The white levels follow.
fn scaled(raw: Raw, white: &mut [u32], gains: &[f64; 3]) -> Raw {
    let mut raw = raw.into_linear();
    let brightest = raw.samples.iter().max().copied().unwrap_or(0);
    let top = |w: u32| f64::from(w.max(brightest.into()));
    let ends = white.iter().zip(gains).map(|(w, g)| top(*w) * g);
    let fit = TOP / ends.fold(1.0, f64::max);
    // From the rounded white levels, so that they undo it exactly
    let mut factors = [0.0; 3];
    for ((w, g), f) in white.iter_mut().zip(gains).zip(&mut factors) {
        let new = (f64::from(*w) * g * fit).round().max(1.0);
        *f = new / f64::from(*w);
        *w = new as u32;
    }
    for pixel in raw.samples.as_chunks_mut::<3>().0 {
        for (s, f) in pixel.iter_mut().zip(&factors) {
            *s = (f64::from(*s) * f).round().min(TOP) as u16;
        }
    }
    raw
}

struct Curve {
    /// Stored value of the original to value for the encoder
    there: Vec<u16>,
    /// Value for the encoder to linear value
    back: Vec<u16>,
    /// White level of each channel
    white: Vec<u32>,
}

const TOP: f64 = 65535.0;

impl Curve {
    fn new(raw: &Raw, white: Vec<u32>) -> Self {
        let highest = white.iter().copied().max().unwrap_or(0);
        // Phones store some values above their white level
        let brightest = raw.samples.iter().map(|s| raw.linear(*s)).max();
        let end = f64::from(highest.max(brightest.unwrap_or(0).into()).min(65535));
        let there = |v| (TOP * (f64::from(raw.linear(v)) / end).sqrt().min(1.0)).round() as u16;
        let back = |v| ((f64::from(v) / TOP).powi(2) * end).round() as u16;
        Self {
            there: (0..=u16::MAX).map(there).collect(),
            back: (0..=u16::MAX).map(back).collect(),
            white,
        }
    }

    fn apply(&self, raw: &Raw) -> Raw {
        let samples = raw.samples.iter().map(|s| self.there[usize::from(*s)]);
        Raw {
            width: raw.width,
            height: raw.height,
            channels: raw.channels,
            bits: 16,
            samples: samples.collect(),
            cfa: raw.cfa.clone(),
            linearization: self.back.iter().map(|v| (*v).into()).collect(),
            ..Raw::default()
        }
    }
}

/// Read the new file and compare it with the original. Single samples differ, but the averages
/// of small areas must not: that finds wrong places, colors and curves.
fn verify(raw: &Raw, curve: &Curve, file: &[u8], distance: f32) -> Result<f64> {
    const AREA: usize = 32;
    let new = read(file, false)?;
    let table: Vec<u32> = curve.back.iter().map(|v| (*v).into()).collect();
    if !new.lossy
        || (new.width, new.height, new.channels) != (raw.width, raw.height, raw.channels)
        || new.cfa != raw.cfa
        || new.linearization != table
        || (!new.white.is_empty() && new.white != curve.white)
    {
        return err("checking the new file failed: it does not describe the original's data");
    }
    let across = raw.width.div_ceil(AREA);
    // Each position of the mosaic on its own
    let (rows, columns) = match raw.cfa[..] {
        [rows @ 1..=8, columns @ 1..=8, ..] => (rows as usize, columns as usize),
        _ => (2, 2),
    };
    let kinds = rows * columns * raw.channels;
    let mut areas = vec![(0i64, 0u32); across * raw.height.div_ceil(AREA) * kinds];
    let mut squares = 0.0;
    for (i, (old, new)) in raw.samples.iter().zip(&new.samples).enumerate() {
        let (at, channel) = (i / raw.channels, i % raw.channels);
        let (x, y) = (at % raw.width, at / raw.width);
        let kind = (y % rows * columns + x % columns) * raw.channels + channel;
        let area = (y / AREA * across + x / AREA) * kinds + kind;
        areas[area].0 += i64::from(*new) - i64::from(curve.there[usize::from(*old)]);
        areas[area].1 += 1;
        let linear = f64::from(curve.back[usize::from(*new)]) - f64::from(raw.linear(*old));
        squares += (linear / f64::from(curve.white[channel])).powi(2);
    }
    // Areas at the border can be tiny, so each counts by its size
    let shift = areas.iter().map(|(sum, n)| match n {
        0 => 0.0,
        n => (*sum as f64 / TOP).powi(2) / f64::from(*n),
    });
    let samples = raw.samples.len() as f64;
    let shift = (shift.sum::<f64>() / samples).sqrt();
    // Real photos: 0.0005 at distance 2, 0.004 at 25
    let limit = 0.002 * f64::from(distance.max(1.0));
    if shift > limit {
        return err("checking the new file failed: its picture differs too much from the original");
    }
    Ok((squares / samples).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lossless::{self, tests::original},
        restore::restore,
        tiff::{
            Tiff,
            writer::{Dir, write},
        },
    };

    #[test]
    fn original_and_shrunk_file_give_the_same_picture() {
        for le in [true, false] {
            let (data, samples) = original(le);
            let shrunk = lossless::shrink(&data, "a.dng", EncoderSettings::default()).unwrap();
            let new = shrink(&data, "a.dng", Settings::default()).unwrap();
            let raw = read(&new.file, false).unwrap();
            assert!(raw.lossy && new.error > 0.0 && new.error < 0.02);
            assert_eq!(raw.linearization.len(), 65536);
            let linear = raw.into_linear().samples;
            let far = |(a, b): (&u16, &u16)| a.abs_diff(*b) > 200;
            assert!(!samples.iter().zip(&linear).any(far));

            let again = shrink(&shrunk, "b.dng", Settings::default()).unwrap();
            let same = read(&again.file, false).unwrap().into_linear();
            assert_eq!(same.samples, linear);
            // The metadata is there, the way back is not
            let (t, first) = Tiff::new(&again.file).unwrap();
            let root = t.ifd(first).unwrap();
            assert!(root.get(EXIF_IFD).is_some() && root.get(XMP).is_some());
            let name = root.get(ORIGINAL_FILE_NAME).unwrap();
            assert_eq!(t.value_bytes(name).unwrap(), b"a.dng\0");
            let e = restore(&again.file).err().unwrap().to_string();
            assert!(e.contains("lossy file"), "{e}");
            // Both know their original and have the same sensor data
            let first = checksums(&new.file).unwrap();
            let second = checksums(&again.file).unwrap();
            assert_eq!(first.compressed, second.compressed);
            let original = read(&data, false).unwrap().sha256();
            for c in [first, second] {
                assert_eq!(c.unchanged, Some(true));
                assert_eq!(c.original.as_ref(), Some(&original));
            }
            // All that isn't picture is kept
            let kept = shrunk::kept(&new.file).unwrap();
            assert_eq!(kept.frame(), original::without_cuts(&data, &kept));
            assert!(kept.cuts.len() == 2 && kept.one_way());
        }
    }

    #[test]
    fn changed_sensor_data_is_noticed() {
        let (data, _) = original(true);
        let mut file = shrink(&data, "a.dng", Settings::default()).unwrap().file;
        let parts = container::open(&file).unwrap().sensor(0).unwrap().layout;
        file[parts.parts[0].end - 1] ^= 1;
        assert_eq!(checksums(&file).unwrap().unchanged, Some(false));
        // A file without the block, like those of older versions
        let (t, first) = Tiff::new(&file).unwrap();
        let mut dir = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        dir.remove(DNG_PRIVATE_DATA);
        let old = checksums(&write(&dir, t.le).unwrap()).unwrap();
        assert!(old.unchanged.is_none() && old.original.is_none());
    }

    #[test]
    fn colors_are_scaled_to_white_balance() {
        let neutral = [0.5, 1.0, 0.625];
        // A grey slope as a camera with weak red and blue sees it, some values above white
        let samples: Vec<u16> = (0..64 * 48 * 3)
            .map(|i| ((i / 3 % 64 * 67) as f64 * neutral[i % 3]) as u16)
            .collect();
        let raw = || Raw {
            width: 64,
            height: 48,
            channels: 3,
            bits: 12,
            samples: samples.clone(),
            white: vec![4095; 3],
            ..Raw::default()
        };
        let mut tags = DngTags {
            main: Dir::default(),
            raw: Dir::default(),
            le: true,
        };
        assert!(gains(&tags, &raw()).is_none());
        let fractions = vec![(1, 2), (1, 1), (5, 8)];
        tags.main.set(AS_SHOT_NEUTRAL, Value::Rational(fractions));
        let factors = gains(&tags, &raw()).unwrap();
        assert_eq!(factors, [2.0, 1.0, 1.6]);

        let mut white = white_levels(&mut tags, &raw());
        let mut new = scaled(raw(), &mut white, &factors);
        new.white = white.clone();
        assert!(white[0] > white[2] && white[2] > white[1]);
        // Grey is grey now, up to the rounding of the samples above
        for [r, g, b] in new.samples.as_chunks::<3>().0 {
            assert!(r.abs_diff(*g) < 40 && b.abs_diff(*g) < 40, "{r} {g} {b}");
        }
        assert_eq!(new.with_white(&[4095; 3]).samples, samples);

        // Not with a black level, and not with a mosaic
        tags.raw.set(BLACK_LEVEL, Value::Long(vec![0; 3]));
        assert!(gains(&tags, &raw()).is_some());
        let mosaic = Raw {
            channels: 1,
            ..raw()
        };
        assert!(gains(&tags, &mosaic).is_none());
        tags.raw.set(BLACK_LEVEL, Value::Rational(vec![(64, 1); 3]));
        assert!(gains(&tags, &raw()).is_none());
    }

    #[test]
    fn no_jpeg_gives_no_preview() {
        let (data, _) = lossless::tests::uncompressed(true, 16);
        let shrunk = lossless::shrink(&data, "a.dng", EncoderSettings::default()).unwrap();
        let new = shrink(&data, "a.dng", Settings::default()).unwrap().file;
        let again = shrink(&shrunk, "b.dng", Settings::default()).unwrap().file;
        let sum = |file: &[u8]| checksums(file).unwrap();
        assert_eq!(sum(&new).compressed, sum(&again).compressed);
        for file in [&new, &again] {
            assert_eq!(sum(file).unchanged, Some(true));
            assert!(shrunk::preview(file).unwrap().is_none());
            assert!(shrink(file, "a.dng", Settings::default()).is_err());
        }
    }

    /// For tests in which size doesn't matter
    fn quick() -> Settings {
        Settings {
            encoder: EncoderSettings {
                effort: 1,
                ..EncoderSettings::default()
            },
            ..Settings::default()
        }
    }

    /// The original with an ID and, if given, another tag for its sensor data
    fn with_raw_tag(tag: Option<(u16, Vec<u8>)>) -> Vec<u8> {
        let (data, _) = original(true);
        let (t, first) = Tiff::new(&data).unwrap();
        let mut root = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        root.set(RAW_DATA_UNIQUE_ID, Value::Bytes(1, vec![7; 16]));
        let Some(Value::Dirs(dirs)) = root.get_mut(SUB_IFDS) else {
            panic!("no list for the sensor data");
        };
        if let Some((tag, bytes)) = tag {
            dirs[0].set(tag, Value::Bytes(7, bytes));
        }
        write(&root, true).unwrap()
    }

    #[test]
    fn corrections_of_stored_values_are_refused() {
        // Each with 8 bytes of parameters
        let list = |ids: &[u32]| {
            let mut list = (ids.len() as u32).to_be_bytes().to_vec();
            for id in ids {
                for v in [*id, 0x0103_0000, 0, 8, 0, 0] {
                    list.extend(v.to_be_bytes());
                }
            }
            list
        };
        for (tag, ids, fine) in [
            (OPCODE_LIST_1, &[][..], true),
            (OPCODE_LIST_1, &[5, 5], true),
            (OPCODE_LIST_1, &[4], true),
            (OPCODE_LIST_1, &[4, 3], false),
            (OPCODE_LIST_1, &[5, 3], false),
            (OPCODE_LIST_2, &[3], true),
        ] {
            let data = with_raw_tag(Some((tag, list(ids))));
            // Lossless always works, but is no way around the refusal
            let shrunk = lossless::shrink(&data, "a.dng", quick().encoder).unwrap();
            for data in [&data, &shrunk] {
                let new = shrink(data, "a.dng", quick());
                assert_eq!(new.is_ok(), fine, "{tag} {ids:?}");
            }
        }
        let cut = with_raw_tag(Some((OPCODE_LIST_1, list(&[5])[..10].to_vec())));
        assert!(shrink(&cut, "a.dng", quick()).is_err());
    }

    #[test]
    fn marked_pixels_are_filled_before_the_loss() {
        // Value 0 marks them; the list of places after it stays
        let opcode = |id: u32| [id, 0x0103_0000, 1, 8, 0, 0].map(u32::to_be_bytes).concat();
        let list = |ids: &[u32]| {
            let count = (ids.len() as u32).to_be_bytes().to_vec();
            [vec![count], ids.iter().map(|id| opcode(*id)).collect()]
                .concat()
                .concat()
        };
        for (ids, left) in [(&[4][..], None), (&[4, 5], Some(list(&[5])))] {
            let data = with_raw_tag(Some((OPCODE_LIST_1, list(ids))));
            let new = shrink(&data, "a.dng", quick()).unwrap().file;
            let t = Tiff::new(&new).unwrap();
            let dir = &t.0.dirs(&t.0.ifd(t.1).unwrap(), SUB_IFDS).unwrap()[0];
            let now = dir.get(OPCODE_LIST_1).map(|e| t.0.value_bytes(e).unwrap());
            assert_eq!(now, left.as_deref());
            // The original's own checksum and list are kept
            let kept = shrunk::kept(&new).unwrap();
            assert_eq!(kept.samples_sha256, read(&data, false).unwrap().digest());
            assert_eq!(kept.frame(), original::without_cuts(&data, &kept));
        }
    }

    #[test]
    fn id_of_the_sensor_data_is_only_kept_without_loss() {
        let data = with_raw_tag(None);
        let has_id = |file: &[u8]| {
            let (t, first) = Tiff::new(file).unwrap();
            t.ifd(first).unwrap().get(RAW_DATA_UNIQUE_ID).is_some()
        };
        assert!(has_id(
            &lossless::shrink(&data, "a.dng", quick().encoder).unwrap()
        ));
        assert!(!has_id(&shrink(&data, "a.dng", quick()).unwrap().file));
    }

    #[test]
    fn no_second_loss() {
        let new = shrink(&original(true).0, "a.dng", Settings::default()).unwrap();
        assert!(shrink(&new.file, "a.dng", Settings::default()).is_err());
        assert!(lossless::shrink(&new.file, "a.dng", EncoderSettings::default()).is_err());
    }

    #[test]
    fn curve_keeps_values_above_white_and_an_old_table() {
        let mut raw = Raw {
            width: 2,
            height: 1,
            channels: 1,
            samples: vec![0, 4244],
            ..Raw::default()
        };
        let near = |a: u16, b: u16| a.abs_diff(b) <= 1;
        let curve = Curve::new(&raw, vec![4095]);
        for v in [0, 1, 100, 4095, 4244] {
            assert!(near(
                curve.back[usize::from(curve.there[usize::from(v)])],
                v
            ));
        }
        raw.linearization = vec![0, 100, 5000, 16383];
        let curve = Curve::new(&raw, vec![16383]);
        // Values beyond the end of a table count as its last one
        for (v, linear) in [(1, 100), (2, 5000), (3, 16383), (4244, 16383)] {
            assert!(near(curve.back[usize::from(curve.there[v])], linear));
        }
    }

    #[test]
    fn a_wrong_picture_is_noticed() {
        let (data, _) = original(true);
        let raw = read(&data, false).unwrap();
        let curve = Curve::new(&raw, vec![4095]);
        let mut curved = curve.apply(&raw);
        let check = |curved: &Raw| {
            let mut dir = Dir::default();
            let tiles = tiles::lossy(curved, 0.5, EncoderSettings::default()).unwrap();
            output::raw_tags(curved, tiles, &mut dir);
            dir.set(CFA_REPEAT, Value::Short(vec![2, 2]));
            dir.set(CFA_PATTERN, Value::Bytes(1, vec![1, 0, 2, 1]));
            dir.set(LINEARIZATION_TABLE, Value::Short(curve.back.clone()));
            verify(&raw, &curve, &write(&dir, true).unwrap(), 0.5)
        };
        assert!(check(&curved).is_ok());
        // The mosaic is off by one column
        curved.samples.rotate_left(1);
        assert!(check(&curved).is_err());
    }

    #[test]
    fn wrong_distances_are_errors() {
        for distance in [0.0, -1.0, 25.1, f32::NAN] {
            let settings = Settings {
                distance,
                ..Settings::default()
            };
            assert!(settings.check().is_err());
        }
        assert!(Settings::default().check().is_ok());
    }
}
