//! Tags that say what the samples of a shrunk file mean. No program may change them, so the sealed block holds a
//! fingerprint of each. XMP, EXIF, color profiles, the crop and other tags are free to change.

use sha2::{Digest, Sha256};

use crate::{
    Result,
    tiff::{Tiff, tags::*, type_size, writer::Dir},
};

/// Without the size and place of the tiles, which packing again may change
const FIXED: [(u16, &str); 24] = [
    (IMAGE_WIDTH, "ImageWidth"),
    (IMAGE_LENGTH, "ImageLength"),
    (BITS_PER_SAMPLE, "BitsPerSample"),
    (COMPRESSION, "Compression"),
    (PHOTOMETRIC, "PhotometricInterpretation"),
    (SAMPLES_PER_PIXEL, "SamplesPerPixel"),
    (PLANAR_CONFIG, "PlanarConfiguration"),
    (CFA_REPEAT, "CFARepeatPatternDim"),
    (CFA_PATTERN, "CFAPattern"),
    (CFA_PLANE_COLOR, "CFAPlaneColor"),
    (CFA_LAYOUT, "CFALayout"),
    (LINEARIZATION_TABLE, "LinearizationTable"),
    (BLACK_LEVEL_REPEAT, "BlackLevelRepeatDim"),
    (BLACK_LEVEL, "BlackLevel"),
    (BLACK_LEVEL_DELTA_H, "BlackLevelDeltaH"),
    (BLACK_LEVEL_DELTA_V, "BlackLevelDeltaV"),
    (WHITE_LEVEL, "WhiteLevel"),
    (ACTIVE_AREA, "ActiveArea"),
    (MASKED_AREAS, "MaskedAreas"),
    (ROW_INTERLEAVE, "RowInterleaveFactor"),
    (COLUMN_INTERLEAVE, "ColumnInterleaveFactor"),
    (OPCODE_LIST_1, "OpcodeList1"),
    (OPCODE_LIST_2, "OpcodeList2"),
    (OPCODE_LIST_3, "OpcodeList3"),
];

/// A tag and the SHA-256 of its value; zeros if the file doesn't have the tag. Absent tags are listed too, so that an
/// added one is noticed, and so that later versions can fix more tags without doubting older files.
pub type Print = (u16, [u8; 32]);

/// The same for both byte orders, and for whole numbers of 16 and 32 bits
fn print(kind: u16, bytes: &[u8], le: bool) -> [u8; 32] {
    let mut hash = Sha256::new();
    let size = match kind {
        // Fractions are two numbers
        5 | 10 => 4,
        _ => type_size(kind).max(1),
    };
    hash.update(if kind == 3 { 4 } else { kind }.to_be_bytes());
    for number in bytes.chunks(size) {
        if kind == 3 {
            hash.update([0; 2]);
        }
        let mut number = number.to_vec();
        if le {
            number.reverse();
        }
        hash.update(number);
    }
    hash.finalize().into()
}

/// The fingerprints for a new file, from the tags of its sensor data. `le` is the byte order of the file.
pub fn prints(raw: &Dir, le: bool) -> Result<Vec<Print>> {
    let print = |(tag, _): &(u16, _)| {
        let value = raw.stored(*tag, le)?;
        Ok((
            *tag,
            value.map_or([0; 32], |(kind, bytes)| print(kind, &bytes, le)),
        ))
    };
    FIXED.iter().map(print).collect()
}

/// Names of the tags that no longer have the value they were sealed with
pub fn changed(t: &Tiff, raw: &crate::tiff::Ifd, sealed: &[Print]) -> Vec<String> {
    let now = |tag| match raw.get(tag) {
        // One that can't be read isn't what it was
        Some(e) => t.value_bytes(e).map_or([1; 32], |b| print(e.kind, b, t.le)),
        None => [0; 32],
    };
    let changed = sealed.iter().filter(|(tag, print)| now(*tag) != *print);
    let name = |tag| FIXED.iter().find(|(t, _)| *t == tag).map(|(_, name)| *name);
    changed
        .map(|(tag, _)| name(*tag).map_or(format!("tag {tag}"), String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_order_and_size_of_numbers_do_not_matter() {
        assert_eq!(print(3, &[1, 2], true), print(3, &[2, 1], false));
        assert_eq!(print(3, &[1, 2], true), print(4, &[1, 2, 0, 0], true));
        let fraction = [1, 0, 0, 0, 2, 0, 0, 0];
        assert_eq!(
            print(5, &fraction, true),
            print(5, &[0, 0, 0, 1, 0, 0, 0, 2], false)
        );
        assert_ne!(print(3, &[1, 2], true), print(3, &[1, 2], false));
        // Bytes have no order
        assert_eq!(print(7, &[1, 2], true), print(7, &[1, 2], false));
    }
}
