//! What all TIFF based raw formats have in common.

use super::{Container, DngTags, PreviewAt, Sensor};
use crate::{
    Result,
    codec::{
        Codec,
        plain::{Order, Packing},
    },
    err,
    layout::{Layout, Shape},
    raw::Raw,
    tiff::{Ifd, Tiff, tags::*, writer::Dir},
};

/// Tags of the raw image that move with it
const RAW_TAGS: [u16; 27] = [
    33421, 33422, 50710, 50711, 50712, 50713, 50714, 50715, 50716, 50717, 50718, 50719, 50720,
    50733, 50737, 50738, 50780, 50829, 50830, 50935, 51008, 51009, 51022, 51041, 51125, 52525,
    52550,
];

/// Tags that describe the original's layout or cover its compressed bytes
fn is_layout(tag: u16) -> bool {
    matches!(tag, 254..=259 | 262 | 266 | 273 | 277..=279 | 284 | 317 | 322..=325 | 330 | 338
        | 339 | 512..=521 | 529..=532 | 50706 | 50707 | 50740 | 50966..=50972 | 50974 | 50975
        | 51111 | 52547 | 52553..=52555)
}

/// On its own it reads files of makers without a module here; shrinking needs one.
pub struct TiffBased<'a> {
    pub tiff: Tiff<'a>,
    /// The first tag list
    pub root: Ifd,
    /// Tag lists of the raw images
    pub frames: Vec<Ifd>,
}

/// Whether a tag list describes sensor data
pub fn is_raw(t: &Tiff, ifd: &Ifd) -> Result<bool> {
    let raw = [photometric::MOSAIC, photometric::LINEAR_RAW].map(u32::from);
    Ok(t.int(ifd, PHOTOMETRIC)?.is_some_and(|p| raw.contains(&p)))
}

/// The tag lists of all raw images; `first` is the position of the first list
pub fn raw_lists(t: &Tiff, first: usize) -> Result<Vec<Ifd>> {
    Ok(TiffBased::new(*t, first)?.frames)
}

impl<'a> TiffBased<'a> {
    pub fn new(tiff: Tiff<'a>, first: usize) -> Result<Self> {
        let mut frames = Vec::new();
        let main = tiff.chain(first)?;
        for ifd in &main {
            let subs = tiff.dirs(ifd, SUB_IFDS)?;
            for ifd in std::iter::once(ifd).chain(&subs) {
                if tiff.int(ifd, NEW_SUBFILE_TYPE)?.unwrap_or(0) == 0 && is_raw(&tiff, ifd)? {
                    frames.push(ifd.clone());
                }
            }
        }
        Ok(Self {
            tiff,
            root: main.into_iter().next().unwrap_or_default(),
            frames,
        })
    }

    pub fn is_dng(&self) -> bool {
        self.root.get(DNG_VERSION).is_some()
    }

    pub fn is_nikon(&self) -> Result<bool> {
        for ifd in &self.frames {
            if self.tiff.int(ifd, COMPRESSION)? == Some(compression::NIKON) {
                return Ok(true);
            }
        }
        Ok(self.text(MAKE)?.to_ascii_uppercase().starts_with("NIKON"))
    }

    /// Text of a tag in the first list, empty if it is absent
    pub fn text(&self, tag: u16) -> Result<String> {
        let Some(e) = self.root.get(tag) else {
            return Ok(String::new());
        };
        let text = String::from_utf8_lossy(self.tiff.value_bytes(e)?);
        Ok(text.trim_end_matches(['\0', ' ']).to_string())
    }

    /// `own` gives the codec for a compression that only this container has
    pub fn sensor_with(
        &self,
        frame: usize,
        own: impl Fn(u32, u32, &Layout) -> Result<Option<Codec>>,
    ) -> Result<Sensor> {
        let (t, ifd) = (&self.tiff, &self.frames[frame]);
        let shape = Shape {
            width: t.need(ifd, IMAGE_WIDTH)? as usize,
            height: t.need(ifd, IMAGE_LENGTH)? as usize,
            channels: t.int(ifd, SAMPLES_PER_PIXEL)?.unwrap_or(1) as usize,
        };
        let (width, height, channels) = (shape.width, shape.height, shape.channels);
        let bits = t.need(ifd, BITS_PER_SAMPLE)?;
        if width == 0
            || height == 0
            || !(1..=4).contains(&channels)
            || bits > 16
            || width * height > 1 << 30
        {
            return err(format!(
                "raw image of {width}x{height}, {channels} channels, {bits} bits is not supported"
            ));
        }
        let planar = channels > 1 && t.int(ifd, PLANAR_CONFIG)?.unwrap_or(1) != 1;
        if planar || t.int(ifd, SAMPLE_FORMAT)?.unwrap_or(1) != 1 {
            return err("floating point or planar raw data is not supported");
        }
        let mut cfa = t.ints(ifd, CFA_REPEAT)?.unwrap_or_default();
        cfa.extend(t.ints(ifd, CFA_PATTERN)?.unwrap_or_default());

        let kind = t.need(ifd, COMPRESSION)?;
        let mut layout = self.layout(ifd, shape)?;
        let codec = match (own(kind, bits, &layout)?, kind) {
            (Some(codec), _) => codec,
            (_, compression::LOSSLESS_JPEG) => Codec::LosslessJpeg,
            (_, compression::JPEG_XL) => Codec::JpegXl,
            _ => return err(format!("compression {kind} is not supported yet")),
        };
        if let Codec::Plain(packing) = &codec {
            layout = layout
                .widened(packing.samples / channels)
                .joined(packing.row);
        }
        Ok(Sensor {
            layout,
            codec,
            bits,
            lossy: kind == compression::JPEG_XL
                && t.float(ifd, JXL_DISTANCE)?.is_some_and(|d| d > 0.0),
            cfa,
            linearization: t.ints(ifd, LINEARIZATION_TABLE)?.unwrap_or_default(),
            white: if self.is_dng() {
                self.white(ifd, bits, channels)?
            } else {
                Vec::new()
            },
        })
    }

    /// DNG's uncompressed data: 16 bits in the byte order of the file, or packed with the highest bit first
    pub fn plain(&self, frame: usize, bits: u32, layout: &Layout) -> Result<Codec> {
        if self.tiff.int(&self.frames[frame], FILL_ORDER)?.unwrap_or(1) != 1 {
            return err("raw data with its bits in reversed order is not supported");
        }
        let samples = layout.tile.width * layout.tile.channels;
        let order = match bits {
            16 => Order::Words { le: self.tiff.le },
            _ => Order::HighFirst,
        };
        if bits < 16 && layout.bytes() >= 2 * layout.frame.samples() {
            return err(format!(
                "the raw data takes more room than its {bits} bits need"
            ));
        }
        Ok(Codec::Plain(Packing::new(order, bits, samples)?))
    }

    /// DNG's white level for each channel; one value counts for all, none means the largest one possible
    fn white(&self, ifd: &Ifd, bits: u32, channels: usize) -> Result<Vec<u32>> {
        let stored = self.tiff.ints(ifd, WHITE_LEVEL).unwrap_or(None);
        let mut white = stored.unwrap_or_default();
        let last = white.last().copied().unwrap_or((1 << bits) - 1);
        white.resize(channels, last);
        Ok(white)
    }

    fn layout(&self, ifd: &Ifd, frame: Shape) -> Result<Layout> {
        let t = &self.tiff;
        let (tile, parts) = if ifd.get(TILE_OFFSETS).is_some() {
            let tile = Shape {
                width: t.need(ifd, TILE_WIDTH)? as usize,
                height: t.need(ifd, TILE_LENGTH)? as usize,
                ..frame
            };
            (tile, t.blocks(ifd, TILE_OFFSETS, TILE_BYTE_COUNTS)?)
        } else {
            let rows = t.int(ifd, ROWS_PER_STRIP)?.map(|r| r as usize);
            let strip = Shape {
                height: rows.unwrap_or(frame.height).min(frame.height),
                ..frame
            };
            (strip, t.blocks(ifd, STRIP_OFFSETS, STRIP_BYTE_COUNTS)?)
        };
        let factor = |tag| Ok::<_, crate::Error>(t.int(ifd, tag)?.unwrap_or(1) as usize);
        let interleave = (factor(ROW_INTERLEAVE)?, factor(COLUMN_INTERLEAVE)?);
        Layout::new(frame, tile, parts, interleave)
    }

    /// The original's tags that stay valid in the new file: all but those for the raw image
    /// in the first list, only those in the second
    pub fn kept_tags(&self) -> Result<DngTags> {
        let [frame] = &self.frames[..] else {
            return err("only files with one raw image can be shrunk");
        };
        let moves = |tag: u16| RAW_TAGS.contains(&tag);
        // The rest isn't even read: some cameras name a thumbnail that isn't there
        let (mut main, mut raw) = (self.root.clone(), frame.clone());
        main.entries.retain(|e| !is_layout(e.tag) && !moves(e.tag));
        raw.entries.retain(|e| moves(e.tag));
        Ok(DngTags {
            main: Dir::load(&self.tiff, &main)?,
            raw: Dir::load(&self.tiff, &raw)?,
            le: self.tiff.le,
        })
    }
}

impl Container for TiffBased<'_> {
    fn frames(&self) -> usize {
        self.frames.len()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        self.sensor_with(frame, |_, _, _| Ok(None))
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let t = &self.tiff;
        let mut found = Vec::new();
        for sub in t.dirs(&self.root, SUB_IFDS)? {
            if is_raw(t, &sub)? {
                continue;
            }
            for (at, len) in [
                (JPEG_OFFSET, JPEG_LENGTH),
                (STRIP_OFFSETS, STRIP_BYTE_COUNTS),
            ] {
                if let [block] = &t.blocks(&sub, at, len)?[..]
                    && t.bytes(block.start, 3).is_ok_and(|b| b == b"\xff\xd8\xff")
                {
                    // One that is cut off is damage, other kinds of pictures don't matter
                    t.bytes(block.start, block.len())?;
                    found.push(PreviewAt {
                        at: block.start,
                        len: block.len(),
                        adobe_rgb: false,
                    });
                }
            }
        }
        Ok(found)
    }

    fn dng_tags(&self, _: &Raw) -> Result<DngTags> {
        err("shrinking files of this maker is not supported yet")
    }
}
