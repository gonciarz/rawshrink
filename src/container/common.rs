//! What the raw formats of the camera makers share: one frame in one piece, metadata in EXIF, white balance and
//! black level in the maker's own form.

use std::ops::Range;

use super::{DngTags, PreviewAt, Sensor};
use crate::{
    Result,
    camera::{self, Area},
    codec::Codec,
    err,
    layout::{Layout, Shape},
    raw::Raw,
    tiff::{
        Ifd, Tiff,
        tags::*,
        writer::{Dir, Value},
    },
};

/// Tags of the first list that mean the same in every file: description, maker, model, orientation, resolution,
/// program, time, artist, XMP, copyright, IPTC, EXIF and GPS
const KEPT: [u16; 17] = [
    270, MAKE, MODEL, 274, 282, 283, 296, 305, 306, 315, XMP, 18246, 18249, 33432, 33723, EXIF_IFD,
    GPS_IFD,
];

/// A frame whose coded data is in one piece
pub fn one_piece(
    data: &[u8],
    frame: Shape,
    part: Range<usize>,
    codec: Codec,
    bits: u32,
    cfa: Vec<u32>,
) -> Result<Sensor> {
    if frame.width == 0
        || frame.height == 0
        || !(8..=16).contains(&bits)
        || frame.samples() > 1 << 30
    {
        return err(format!(
            "raw image of {}x{} with {bits} bits is not supported",
            frame.width, frame.height
        ));
    }
    if part.is_empty() || part.end > data.len() {
        return err("file is cut short: sensor data is missing");
    }
    Ok(Sensor {
        layout: Layout::new(frame, frame, vec![part], (1, 1))?,
        codec,
        bits,
        lossy: false,
        cfa,
        linearization: Vec::new(),
        white: Vec::new(),
    })
}

/// The mosaic from EXIF, which has its size in front
pub fn exif_cfa(t: &Tiff, exif: &Ifd) -> Result<Vec<u32>> {
    if let Some(e) = exif.get(EXIF_CFA_PATTERN)
        && let [0, 2, 0, 2, colors @ ..] | [2, 0, 2, 0, colors @ ..] = t.value_bytes(e)?
        && let Some(cfa) = mosaic(colors)
    {
        return Ok(cfa);
    }
    err("the file doesn't say which color the pixels have")
}

/// Colors of a 2x2 mosaic in DNG's form, if there are one red, one blue and two green ones
pub fn mosaic(colors: &[u8]) -> Option<Vec<u32>> {
    let colors = colors.get(..4)?;
    let mut sorted = colors.to_vec();
    sorted.sort_unstable();
    let numbers = [2, 2].into_iter().chain(colors.iter().map(|c| (*c).into()));
    (sorted == [0, 1, 1, 2]).then(|| numbers.collect())
}

/// Light and color of the photo, as the camera wrote them
pub struct Levels {
    /// Gains for red, green and blue
    pub gains: [u32; 3],
    /// Value without light for red, the two greens and blue, if the file says it
    pub black: Option<[u32; 4]>,
    /// The part of the frame that the camera shows, if the file says it
    pub shown: Option<Area>,
}

impl Levels {
    fn neutral(&self) -> Result<Vec<(u32, u32)>> {
        match self.gains {
            [r, g, b] if r > 0 && g > 0 && b > 0 => Ok(vec![(g, r), (1, 1), (g, b)]),
            _ => err("the file has no white balance"),
        }
    }
}

/// Values for red, green, green and blue at their places in the mosaic
fn in_mosaic([r, g, g2, b]: [u32; 4], cfa: &[u32]) -> Vec<u32> {
    let mut green = [g, g2].into_iter();
    let value = |c: &u32| match c {
        0 => r,
        2 => b,
        _ => green.next().unwrap_or(g),
    };
    cfa.iter().skip(2).map(value).collect()
}

/// Tags for the DNG: the general ones of `root`, the levels and what the table knows about the camera
pub fn dng_tags(t: &Tiff, root: &Ifd, raw: &Raw, levels: Levels) -> Result<DngTags> {
    let mut kept = root.clone();
    kept.entries.retain(|e| KEPT.contains(&e.tag));
    let mut tags = DngTags {
        main: Dir::load(t, &kept)?,
        raw: Dir::default(),
        le: t.le,
    };
    let (make, model) = (text(t, root, MAKE)?, text(t, root, MODEL)?);
    camera::add_to(&mut tags, &make, &model, raw, levels.shown)?;
    let (main, dir) = (&mut tags.main, &mut tags.raw);
    main.set(AS_SHOT_NEUTRAL, Value::Rational(levels.neutral()?));
    if let [height, width, colors @ ..] = &raw.cfa[..] {
        dir.set(
            CFA_REPEAT,
            Value::Short(vec![*height as u16, *width as u16]),
        );
        dir.set(
            CFA_PATTERN,
            Value::Bytes(1, colors.iter().map(|c| *c as u8).collect()),
        );
    }
    match levels.black {
        Some([a, b, c, d]) if a == b && b == c && c == d => {
            dir.set(BLACK_LEVEL, Value::Long(vec![a]));
        }
        Some(black) if raw.cfa.len() == 6 => {
            dir.set(BLACK_LEVEL_REPEAT, Value::Short(vec![2, 2]));
            dir.set(BLACK_LEVEL, Value::Long(in_mosaic(black, &raw.cfa)));
        }
        Some(_) => return err("the file has an unknown kind of black level"),
        None if dir.get_mut(BLACK_LEVEL).is_none() => return err("the file has no black level"),
        None => {}
    }
    Ok(tags)
}

/// Text of a tag without the filler at its end
pub fn text(t: &Tiff, ifd: &Ifd, tag: u16) -> Result<String> {
    let Some(e) = ifd.get(tag) else {
        return Ok(String::new());
    };
    let text = String::from_utf8_lossy(t.value_bytes(e)?).into_owned();
    let text = text.split('\0').next().unwrap_or_default();
    Ok(text.trim().to_string())
}

/// The first four values of a tag, if it has that many
pub fn four(t: &Tiff, ifd: &Ifd, tag: u16) -> Result<Option<[u32; 4]>> {
    let values = t.ints(ifd, tag)?.unwrap_or_default();
    Ok(values.get(..4).and_then(|v| v.try_into().ok()))
}

/// The JPEG at a place in the file, if there is one worth keeping as preview
pub fn preview(data: &[u8], at: usize, len: usize, adobe_rgb: bool) -> Option<PreviewAt> {
    let jpeg = data.get(at..at.checked_add(len)?)?;
    // Smaller ones are thumbnails and stay with the kept bytes
    let found = len > 50_000 && jpeg.starts_with(b"\xff\xd8\xff");
    found.then_some(PreviewAt { at, len, adobe_rgb })
}

/// JPEGs that tag lists name in one of the two usual ways
pub fn previews(t: &Tiff, lists: &[Ifd], adobe_rgb: bool) -> Result<Vec<PreviewAt>> {
    let mut found = Vec::new();
    for ifd in lists {
        for (at, len) in [
            (JPEG_OFFSET, JPEG_LENGTH),
            (STRIP_OFFSETS, STRIP_BYTE_COUNTS),
        ] {
            if let [block] = &t.blocks(ifd, at, len)?[..] {
                found.extend(preview(t.data, block.start, block.len(), adobe_rgb));
            }
        }
    }
    Ok(found)
}

/// The tags in the EXIF block of a JPEG
pub fn jpeg_exif(jpeg: &[u8]) -> Option<(Tiff<'_>, Ifd)> {
    let (mut at, big) = (
        2,
        Tiff {
            data: jpeg,
            le: false,
        },
    );
    loop {
        let (marker, len) = (big.u16(at).ok()?, usize::from(big.u16(at + 2).ok()?));
        let content = big.bytes(at + 4, len.checked_sub(2)?).ok()?;
        if let (0xffe1, Some(exif)) = (marker, content.strip_prefix(b"Exif\0\0")) {
            let (t, first) = Tiff::new(exif).ok()?;
            return Some((t, t.ifd(first).ok()?));
        }
        if !(0xffe0..=0xffef).contains(&marker) {
            return None;
        }
        at += 2 + len;
    }
}

/// The EXIF list and in it the MakerNote
pub fn exif_and_note(t: &Tiff, root: &Ifd) -> Result<(Ifd, Range<usize>)> {
    let exif = t.ifd(t.need(root, EXIF_IFD)? as usize)?;
    let Some(note) = exif.get(MAKER_NOTE) else {
        return err("the file has no MakerNote");
    };
    let note = note.offset..note.offset + t.value_bytes(note)?.len();
    Ok((exif, note))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_go_to_their_colors() {
        // Blue first
        let cfa = mosaic(&[2, 1, 1, 0]).unwrap();
        assert_eq!(in_mosaic([10, 20, 21, 30], &cfa), [30, 20, 21, 10]);
        assert!(mosaic(&[0, 1, 1, 1]).is_none() && mosaic(&[0, 1]).is_none());
    }
}
