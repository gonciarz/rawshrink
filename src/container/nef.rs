//! Nikon NEF: coding, color and lens are described in the MakerNote.

use super::{Container, DngTags, PreviewAt, Sensor, tiff_based::TiffBased};
use crate::{
    Result, camera,
    codec::{
        Codec,
        nikon::Params,
        plain::{Order, Packing},
    },
    err,
    layout::Layout,
    raw::Raw,
    tiff::{Ifd, Tiff, tags::*, writer::Value},
};

/// Tags of the MakerNote
mod note {
    /// Where positions inside the note count from
    pub const BASE: usize = 10;

    pub const WHITE_BALANCE: u16 = 0x0c;
    pub const PREVIEW: u16 = 0x11;
    pub const SERIAL_NUMBER: u16 = 0x1d;
    pub const COLOR_SPACE: u16 = 0x1e;
    pub const BLACK_LEVEL: u16 = 0x3d;
    pub const LENS: u16 = 0x84;
    pub const CODING: u16 = 0x96;
}

pub struct Nef<'a>(pub TiffBased<'a>);

/// The MakerNote: a TIFF of its own, whose positions count from inside the note
struct Note<'a> {
    tiff: Tiff<'a>,
    tags: Ifd,
}

impl<'a> Nef<'a> {
    fn note(&self) -> Result<Note<'a>> {
        let t = &self.0.tiff;
        let exif = t.ifd(t.need(&self.0.root, EXIF_IFD)? as usize)?;
        let Some(note) = exif.get(MAKER_NOTE) else {
            return err("NEF has no MakerNote");
        };
        let note = t.value_bytes(note)?;
        if note.get(..6) != Some(b"Nikon\0") {
            return err("NEF has an unknown kind of MakerNote");
        }
        let (tiff, first) = Tiff::new(note.get(note::BASE..).unwrap_or_default())?;
        let tags = tiff.ifd(first)?;
        Ok(Note { tiff, tags })
    }

    /// Data that the file calls uncompressed
    fn plain(&self, bits: u32, layout: &Layout) -> Result<Codec> {
        let (le, samples) = (self.0.tiff.le, layout.frame.width * layout.frame.channels);
        let words = Packing::new(Order::Words { le }, bits, samples)?;
        let packed = Packing::new(Order::HighFirst, bits, samples)?;
        let fits = |p: &Packing| layout.bytes() == p.row * layout.frame.height;
        if fits(&words) {
            return Ok(Codec::Plain(words));
        }
        if fits(&packed) && !le {
            return Ok(Codec::Plain(packed));
        }
        // Compact cameras, all with the low byte first, change the order of rows or bytes.
        // Their files don't say so, and a wrong order would pass the proof: only models that were checked
        if fits(&packed) && layout.parts.len() == 1 {
            let swapped = Packing::new(Order::HighFirstSwapped, bits, samples)?;
            match self.0.text(MODEL)?.as_str() {
                "COOLPIX B700" | "COOLPIX P950" | "COOLPIX P1000" | "COOLPIX P1100"
                    if fits(&swapped) =>
                {
                    return Ok(Codec::Plain(swapped));
                }
                "E8400" | "E8800" => return Ok(Codec::Plain(packed.in_fields())),
                _ => {}
            }
        }
        err("this order of uncompressed raw data is not supported")
    }

    /// Data without a table for decoding: newer cameras call uncompressed data compressed if it is packed.
    /// They fill up each row to a multiple of 16 bytes, some don't.
    fn packed(&self, bits: u32, layout: &Layout) -> Result<Codec> {
        let (frame, len) = (layout.frame, layout.bytes());
        // The D100 stores full groups of ten pixels, a few more than it says
        if bits == 12 && frame.channels == 1 {
            let tens = Packing::new(Order::Tens, bits, frame.width.next_multiple_of(10))?;
            if len == tens.row * frame.height {
                return Ok(Codec::Plain(tens));
            }
        }
        let packing = Packing::new(Order::LowFirst, bits, frame.width * frame.channels)?;
        let row = len / frame.height;
        let fits = len == row * frame.height
            && (row == packing.row || row == packing.row.next_multiple_of(16));
        if self.0.tiff.le && fits {
            return Ok(Codec::Plain(packing.with_row(row)));
        }
        err("NEF with High Efficiency, small RAW or an unknown kind of raw data is not supported")
    }
}

impl Container for Nef<'_> {
    fn frames(&self) -> usize {
        self.0.frames()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        self.0.sensor_with(frame, |kind, bits, layout| match kind {
            compression::NONE => self.plain(bits, layout).map(Some),
            compression::NIKON => {
                let note = self.note()?;
                Ok(Some(match note.tags.get(note::CODING) {
                    Some(_) => Codec::Nikon(note.coding(bits)?),
                    None => self.packed(bits, layout)?,
                }))
            }
            _ => Ok(None),
        })
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        let adobe_rgb = self.note().is_ok_and(|n| n.adobe_rgb());
        let previews = self.0.previews()?.into_iter();
        Ok(previews.map(|p| PreviewAt { adobe_rgb, ..p }).collect())
    }

    /// What a DNG needs and a NEF only says in Nikon's own way
    fn dng_tags(&self, raw: &Raw) -> Result<DngTags> {
        let mut tags = self.0.kept_tags()?;
        camera::add_to(&mut tags, "NIKON", &self.0.text(MODEL)?, raw, None)?;
        if !raw.linearization.is_empty() {
            let curve = raw.linearization.iter().map(|v| *v as u16).collect();
            tags.raw.set(LINEARIZATION_TABLE, Value::Short(curve));
        }

        let note = self.note()?;
        if let Some(black) = note.black(raw.bits)? {
            tags.raw.set(BLACK_LEVEL, Value::Long(vec![black]));
        }
        let main = &mut tags.main;
        main.set(AS_SHOT_NEUTRAL, Value::Rational(note.neutral()?));
        let (serial, lens) = (note.serial_number()?, note.lens()?);
        if let Some(serial) = &serial {
            main.ascii(CAMERA_SERIAL_NUMBER, serial);
        }
        if let Some(lens) = &lens {
            main.set(LENS_INFO, Value::Rational(lens.clone()));
        }

        let Some(Value::Dirs(exif)) = main.get_mut(EXIF_IFD) else {
            return err("NEF has no EXIF data");
        };
        if let [exif] = &mut exif[..] {
            if let Some(Value::Stored(_, count, bytes)) = exif.get_mut(MAKER_NOTE) {
                note.drop_preview(bytes)?;
                *count = bytes.len() as u32;
            }
            if let Some(serial) = &serial {
                exif.ascii(BODY_SERIAL_NUMBER, serial);
            }
            if let Some(lens) = lens {
                exif.ascii(LENS_MODEL, &lens_name(&lens));
                exif.set(LENS_SPECIFICATION, Value::Rational(lens));
            }
        }
        Ok(tags)
    }
}

type Rationals = Vec<(u32, u32)>;

impl Note<'_> {
    fn adobe_rgb(&self) -> bool {
        let space = self.tiff.int(&self.tags, note::COLOR_SPACE);
        space.ok().flatten() == Some(2)
    }

    /// The first `n` values of a RATIONAL tag
    fn rationals(&self, tag: u16, n: usize) -> Result<Option<Rationals>> {
        match self.tags.get(tag) {
            Some(e) if e.kind == 5 && e.count >= n => {
                let v = |i: usize| self.tiff.u32(e.offset + 4 * i);
                let pairs = (0..n).map(|i| Ok((v(2 * i)?, v(2 * i + 1)?)));
                pairs.collect::<Result<_>>().map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Camera color of a neutral surface in the light of the photo
    fn neutral(&self) -> Result<Rationals> {
        match self.rationals(note::WHITE_BALANCE, 2)?.as_deref() {
            // Gains for red and blue; the neutral color is their inverse
            Some([(r, rd), (b, bd)]) if *r > 0 && *b > 0 && *rd > 0 && *bd > 0 => {
                Ok(vec![(*rd, *r), (1, 1), (*bd, *b)])
            }
            _ => err("NEF has no white balance"),
        }
    }

    /// Value of a pixel without light. Older cameras don't say it: they subtract it themselves
    fn black(&self, bits: u32) -> Result<Option<u32>> {
        let Some(levels) = self.tiff.ints(&self.tags, note::BLACK_LEVEL)? else {
            return Ok(None);
        };
        // Written for 14 bits, also in files with 12
        match levels[..] {
            [a, b, c, d]
                if a == b && b == c && c == d && bits <= 14 && a % (1 << (14 - bits)) == 0 =>
            {
                Ok(Some(a >> (14 - bits)))
            }
            _ => err("NEF has an unknown kind of black level"),
        }
    }

    fn serial_number(&self) -> Result<Option<String>> {
        let Some(e) = self.tags.get(note::SERIAL_NUMBER) else {
            return Ok(None);
        };
        let serial = String::from_utf8_lossy(self.tiff.value_bytes(e)?);
        let serial = serial.trim_matches(['\0', ' ']);
        Ok((!serial.is_empty()).then(|| serial.to_string()))
    }

    /// Shortest and longest focal length, and the largest aperture at both
    fn lens(&self) -> Result<Option<Rationals>> {
        let lens = self.rationals(note::LENS, 4)?;
        Ok(lens.filter(|l| l.iter().all(|(a, b)| *a > 0 && *b > 0)))
    }

    /// How the sensor data is coded
    fn coding(&self, bits: u32) -> Result<Params> {
        let m = &self.tiff;
        let Some(entry) = self.tags.get(note::CODING) else {
            return err("NEF has no table for its raw data");
        };
        let at = entry.offset;
        let u = |offset: usize| m.u16(at + offset);
        let version = m.bytes(at, 2)?;
        let first = match bits {
            12 => 0,
            14 => 3,
            _ => return err(format!("NEF with {bits} bits is not supported")),
        };
        let mut params = Params {
            bits,
            table: first,
            start: [[u(2)?.into(), u(4)?.into()], [u(6)?.into(), u(8)?.into()]],
            split: 0,
            curve: Vec::new(),
        };
        if version[0] == 0x46 {
            params.table += 2;
            return Ok(params);
        }
        let points = u(10)? as usize;
        // Newer cameras store positions of a quarter of the range
        let range = match version {
            [0x44, 0x10] if bits == 12 && (2..=1 << bits).contains(&points) => 0,
            [0x44, 0x20] => 1 << bits,
            [0x44, 0x40] => 1 << (bits - 2),
            _ => return err("this kind of lossy compressed NEF is not supported"),
        };
        let end = if range == 0 { 12 + 2 * points } else { 564 };
        if entry.count < end {
            return err("NEF has a damaged table for its raw data");
        }
        if range == 0 {
            params.curve = (0..=points)
                .map(|i| Ok(u(12 + 2 * i.min(points - 1))?.into()))
                .collect::<Result<_>>()?;
            return Ok(params);
        }
        if points != 257 {
            return err("this kind of lossy compressed NEF is not supported");
        }
        // Points at equal distances, with straight lines between them
        let step = range / (points - 1);
        params.curve = (0..=range)
            .map(|i| {
                let (n, part) = (i / step, (i % step) as u32);
                let a: u32 = u(12 + 2 * n)?.into();
                if part == 0 {
                    return Ok(a);
                }
                let b: u32 = u(14 + 2 * n)?.into();
                Ok((a * (step as u32 - part) + b * part) / step as u32)
            })
            .collect::<Result<_>>()?;
        params.split = u(562)?.into();
        Ok(params)
    }

    /// The usable copy of the MakerNote does without the small JPEG at its end;
    /// the sealed original keeps it
    fn drop_preview(&self, bytes: &mut Vec<u8>) -> Result<()> {
        let (m, base) = (&self.tiff, note::BASE);
        let Some(at) = m.int(&self.tags, note::PREVIEW)? else {
            return Ok(());
        };
        let preview = m.ifd(at as usize)?;
        let (Some(start), Some(len)) = (preview.get(JPEG_OFFSET), preview.get(JPEG_LENGTH)) else {
            return Ok(());
        };
        let (from, size) = (m.u32(start.offset)? as usize, m.u32(len.offset)? as usize);
        // Only if nothing but padding follows and no other tag points behind its start
        let others = self.tags.entries.iter().chain(&preview.entries);
        let clear = others
            .into_iter()
            .all(|e| m.value_bytes(e).is_ok_and(|v| e.offset + v.len() <= from));
        if clear && size > 0 && m.data[from.min(m.data.len())..].len() < size + 16 {
            for slot in [start.offset, len.offset] {
                bytes[base + slot..base + slot + 4].fill(0);
            }
            bytes.truncate(base + from);
        }
        Ok(())
    }
}

/// "18-200mm f/3.5-5.6", because the exact name would need a table of all lenses
fn lens_name(lens: &[(u32, u32)]) -> String {
    let v: Vec<f64> = lens.iter().map(|(a, b)| *a as f64 / *b as f64).collect();
    let range = |a: f64, b: f64| match a == b {
        true => format!("{a}"),
        false => format!("{a}-{b}"),
    };
    format!("{}mm f/{}", range(v[0], v[1]), range(v[2], v[3]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        container,
        layout::Shape,
        raw::Proof,
        read::read,
        tiff::writer::{Dir, write},
    };

    /// A small NEF: version of the table, split row, filler behind the data
    fn nef(version: u8, bits: u32, split: u16, samples: &[u16], filler: &[u8]) -> Vec<u8> {
        let (w, h) = (40, samples.len() / 40);
        let short = |v: u16| v.to_be_bytes();
        let mut table = vec![0x44, version];
        [900u16, 901, 902, 903, 257]
            .iter()
            .for_each(|v| table.extend(short(*v)));
        let top = (1u32 << bits) - 1;
        (0..257).for_each(|i| table.extend(short((top * i * i / 65536) as u16)));
        table.resize(562, 0);
        table.extend(short(split));
        let mut maker = Dir::default();
        maker.set(note::CODING, Value::Bytes(7, table));
        let mut note = b"Nikon\0\x02\x10\0\0".to_vec();
        note.extend(write(&maker, false).unwrap());
        let mut exif = Dir::default();
        exif.set(MAKER_NOTE, Value::Bytes(7, note));
        let params = Params {
            bits,
            table: if bits == 12 { 0 } else { 3 },
            start: [[900, 901], [902, 903]],
            split: split.into(),
            curve: Vec::new(),
        };
        let shape = Shape {
            width: w,
            height: h,
            channels: 1,
        };
        let mut coded = params.encode(shape, samples).unwrap();
        coded.extend(filler);
        let mut root = Dir::default();
        root.set(NEW_SUBFILE_TYPE, Value::Long(vec![0]));
        root.set(IMAGE_WIDTH, Value::Long(vec![w as u32]));
        root.set(IMAGE_LENGTH, Value::Long(vec![h as u32]));
        root.set(BITS_PER_SAMPLE, Value::Short(vec![bits as u16]));
        root.set(COMPRESSION, Value::Short(vec![34713]));
        root.set(PHOTOMETRIC, Value::Short(vec![photometric::MOSAIC]));
        root.set_blocks(STRIP_OFFSETS, STRIP_BYTE_COUNTS, vec![coded]);
        root.set(EXIF_IFD, Value::Dirs(vec![exif]));
        write(&root, false).unwrap()
    }

    fn noise(n: usize) -> Vec<u16> {
        (0..n).map(|i| (850 + i * 7919 % 97) as u16).collect()
    }

    #[test]
    fn rounded_nef_keeps_stored_values() {
        for (version, bits, count) in [(0x20, 12, 4097), (0x20, 14, 16385), (0x40, 14, 4097)] {
            let samples = noise(800);
            let raw = read(&nef(version, bits, 0, &samples, &[]), true).unwrap();
            assert_eq!(raw.samples, samples);
            assert_eq!(raw.proof, Proof::ReencodedIdentical);
            assert!(raw.rounded && !raw.lossy);
            assert_eq!(raw.linearization.len(), count);
            assert_eq!(raw.linearization[count - 1], (1 << bits) - 1);
            assert!(raw.linearization.is_sorted());
        }
    }

    #[test]
    fn filler_does_not_spoil_the_proof() {
        let samples = noise(800);
        let file = nef(0x20, 12, 0, &samples, &[1, 2, 3]);
        let raw = read(&file, true).unwrap();
        assert_eq!(raw.samples, samples);
        assert_eq!(raw.proof, Proof::ReencodedIdentical);
        let sensor = container::open(&file).unwrap().sensor(0).unwrap();
        let behind = sensor.layout.parts[0].end - raw.coded[0].end;
        assert!((3..=4).contains(&behind));
    }

    #[test]
    fn values_beyond_the_curve_only_behind_the_split() {
        // Small steps, which the coarser table can write exactly; from row 10 on down to -3
        let samples: Vec<u16> = (0..800)
            .map(|i| ((i * 7919 % 97 % 6) as u16).wrapping_sub(if i < 400 { 0 } else { 3 }))
            .collect();
        let split = read(&nef(0x20, 12, 10, &samples, &[]), true).unwrap();
        assert_eq!(split.samples, samples);
        assert_eq!(split.proof, Proof::ReencodedIdentical);
        let curve = &split.linearization;
        assert_eq!(curve.len(), 0x10000);
        assert_eq!((curve[0xffff], curve[0x7fff]), (curve[0], 4095));
        assert!(read(&nef(0x20, 12, 0, &samples, &[]), true).is_err());
        let mut low = noise(800);
        low[790] = 0xfff8;
        assert!(read(&nef(0x20, 12, 0, &low, &[]), true).is_err());
    }
}
