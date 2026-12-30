//! The shrunk file: a DNG with the sensor data and, if the original has a JPEG, one preview in JPEG XL, and the sealed original.

use crate::{
    Result, fixed,
    preview::Picture,
    raw::Raw,
    sealed::{Kind, Sealed},
    tiff::{
        tags::*,
        writer::{Dir, DngTags, Value, write},
    },
    tiles::Tiles,
};

/// The preview as `build` takes it
pub fn in_jxl(picture: Option<&Picture>, distance: f32) -> Result<Option<(&Picture, Vec<u8>)>> {
    picture.map(|p| Ok((p, p.to_jxl(distance)?))).transpose()
}

/// The first list is `tags.main` with the preview, given as picture and as JPEG XL. Without a preview it holds the
/// sensor data itself, as in many cameras' DNGs. `sealed` gets the fingerprints of the tags that must not change.
pub fn build(
    tags: DngTags,
    raw: &Raw,
    tiles: Tiles,
    preview: Option<(&Picture, Vec<u8>)>,
    sealed: &mut Sealed,
) -> Result<Vec<u8>> {
    let DngTags {
        mut main,
        raw: mut raw_dir,
        le,
    } = tags;
    let needs_1_7_1 = tiles.interleave > 1;
    raw_tags(raw, tiles, &mut raw_dir);
    sealed.fixed = fixed::prints(&raw_dir, le)?;
    let private = Value::Bytes(1, sealed.to_bytes()?);
    main.set(DNG_PRIVATE_DATA, private);
    main.set(DNG_VERSION, Value::Bytes(1, vec![1, 7, 1, 0]));
    let backward = vec![1, 7, needs_1_7_1.into(), 0];
    main.set(DNG_BACKWARD_VERSION, Value::Bytes(1, backward));
    match preview {
        Some((picture, jxl)) => {
            preview_tags(picture, jxl, &mut main);
            main.set(SUB_IFDS, Value::Dirs(vec![raw_dir]));
        }
        None => main.extend(raw_dir),
    }
    write(&main, le)
}

fn picture_tags(dir: &mut Dir, kind: u32, size: (usize, usize), bits: Vec<u16>, colors: u16) {
    dir.set(NEW_SUBFILE_TYPE, Value::Long(vec![kind]));
    dir.set(IMAGE_WIDTH, Value::Long(vec![size.0 as u32]));
    dir.set(IMAGE_LENGTH, Value::Long(vec![size.1 as u32]));
    dir.set(SAMPLES_PER_PIXEL, Value::Short(vec![bits.len() as u16]));
    dir.set(BITS_PER_SAMPLE, Value::Short(bits));
    dir.set(COMPRESSION, Value::Short(vec![compression::JPEG_XL as u16]));
    dir.set(PHOTOMETRIC, Value::Short(vec![colors]));
    dir.set(PLANAR_CONFIG, Value::Short(vec![1]));
}

fn preview_tags(picture: &Picture, jxl: Vec<u8>, dir: &mut Dir) {
    let size = (picture.width, picture.height);
    picture_tags(dir, 1, size, vec![8; 3], photometric::RGB);
    dir.set(TILE_WIDTH, Value::Long(vec![size.0 as u32]));
    dir.set(TILE_LENGTH, Value::Long(vec![size.1 as u32]));
    dir.set_blocks(TILE_OFFSETS, TILE_BYTE_COUNTS, vec![jxl]);
    const SRGB: u32 = 2;
    dir.set(PREVIEW_COLOR_SPACE, Value::Long(vec![SRGB]));
}

pub fn raw_tags(raw: &Raw, tiles: Tiles, dir: &mut Dir) {
    let colors = match raw.channels {
        1 if !raw.cfa.is_empty() => photometric::MOSAIC,
        _ => photometric::LINEAR_RAW,
    };
    let bits = vec![16; raw.channels];
    picture_tags(dir, 0, (raw.width, raw.height), bits, colors);
    dir.set(JXL_DISTANCE, Value::Float(vec![tiles.distance]));
    // Without this tag readers would derive it from the 16 bits
    if dir.get_mut(WHITE_LEVEL).is_none() {
        let white = (1 << raw.bits) - 1;
        dir.set(WHITE_LEVEL, Value::Long(vec![white; raw.channels]));
    }
    set_tiles(dir, tiles);
}

pub fn set_tiles(dir: &mut Dir, tiles: Tiles) {
    dir.set(TILE_WIDTH, Value::Long(vec![tiles.tile as u32]));
    dir.set(TILE_LENGTH, Value::Long(vec![tiles.tile as u32]));
    dir.set_blocks(TILE_OFFSETS, TILE_BYTE_COUNTS, tiles.data);
    if tiles.interleave > 1 {
        let factor = tiles.interleave as u16;
        dir.set(ROW_INTERLEAVE, Value::Short(vec![factor]));
        dir.set(COLUMN_INTERLEAVE, Value::Short(vec![factor]));
    }
}

/// Bytes behind the sensor data that no tag names, like Samsung's block.
/// `end`: where the original's sensor data ends
pub fn trailer(original: &[u8], end: usize) -> &[u8] {
    if end == 0 || !original.ends_with(b"SEFT") {
        return &[];
    }
    let rest = &original[end..];
    // The end marker of the lossless JPEG stays with the sensor data
    rest.strip_prefix(b"\xff\xd9").unwrap_or(rest)
}

/// The same for the original of a shrunk file
pub fn sealed_trailer<'a>(original: &'a [u8], sealed: &Sealed) -> &'a [u8] {
    let last = sealed.cuts.iter().rfind(|c| c.kind == Kind::Sensor);
    trailer(original, last.map_or(0, |c| c.at + c.len))
}
