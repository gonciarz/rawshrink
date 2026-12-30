//! From an original raw to DNG 1.7.1 with lossless JPEG XL.

use crate::{
    Result,
    codec::Codec,
    compare::compare,
    container, err,
    original::{lose, previews, without_cuts},
    output, preview,
    raw::{Proof, Raw},
    read::{read, read_only_frame},
    repack::repack,
    restore::restore_decoded,
    sealed::{Cut, Kind, Sealed},
    shrunk::{is_shrunk, kept},
    tiff::{Tiff, tags::*},
    tiles::{self, EncoderSettings},
};

/// Shrink an original, or repack a file that is already shrunk. The result has been read, restored if that is
/// possible (see `can_be_restored`), and compared with the input before it is returned.
pub fn shrink(data: &[u8], file_name: &str, settings: EncoderSettings) -> Result<Vec<u8>> {
    settings.check()?;
    if is_shrunk(data)? {
        return repack(data, settings);
    }
    let original = container::open(data)?;
    let raw = read_only_frame(data, &*original, true)?;
    let codec = original.sensor(0)?.codec;
    let one_way = matches!(codec, Codec::Foreign(_));
    if let Codec::Foreign(coding) = &codec
        && !coding.gains()
    {
        return err(format!(
            "{} is about as small as JPEG XL without loss, and the original could not be restored; use lossy",
            raw.compression
        ));
    }
    if !one_way && raw.proof != Proof::ReencodedIdentical {
        return err(format!(
            "the original can't be rebuilt from this kind of sensor data ({})",
            raw.compression
        ));
    }
    // A RAF keeps its metadata inside the JPEG, which `restore` makes anew
    if !one_way && Tiff::new(data).is_err() {
        return err("this format can't be restored yet from uncompressed data; use lossy");
    }
    let mut cuts = vec![sensor_cut(&raw)?];
    let (picture, preview_cuts) = previews(data, &*original)?;
    cuts.extend(preview_cuts);
    if one_way {
        cuts.iter_mut().for_each(|c| lose(data, c));
    }
    let mut sealed = Sealed::new(data, file_name, raw.digest(), cuts)?;
    let mut tags = original.dng_tags(&raw)?;
    if !file_name.is_empty() {
        tags.main.ascii(ORIGINAL_FILE_NAME, file_name);
    }

    let (tiles, preview) = rayon::join(
        || tiles::lossless(&raw, settings),
        || output::in_jxl(picture.as_ref(), preview::FINE),
    );
    let mut file = output::build(tags, &raw, tiles?, preview?, &mut sealed)?;
    file.extend_from_slice(output::sealed_trailer(data, &sealed));
    if one_way && file.len() >= data.len() {
        return err(
            "the new file would not be smaller, and the original could not be restored; use lossy",
        );
    }
    verify(data, &raw, &sealed, &file)?;
    Ok(file)
}

fn sensor_cut(raw: &Raw) -> Result<Cut> {
    let [coded] = &raw.coded[..] else {
        return err("sensor data in several strips or tiles is not supported yet");
    };
    Ok(Cut {
        kind: Kind::Sensor,
        adobe_rgb: false,
        at: coded.start,
        len: coded.len(),
        width: raw.width as u32,
        height: raw.height as u32,
    })
}

/// Restore the new file, if that is possible, and compare it with the original
fn verify(data: &[u8], raw: &Raw, sealed: &Sealed, file: &[u8]) -> Result<()> {
    let new = read(file, false)?;
    if new.lossy || !compare(raw, &new).identical() {
        return err("checking the new file failed: its sensor data differs from the original");
    }
    if sealed.one_way() {
        let kept = kept(file)?;
        return match kept == *sealed && kept.frame() == without_cuts(data, &kept) {
            true => Ok(()),
            false => err("checking the new file failed: its original metadata is damaged"),
        };
    }
    let back = restore_decoded(file, &new)?.file;
    let mut at = 0;
    let previews = sealed.cuts.iter().filter(|c| c.kind == Kind::Preview);
    let ends = previews
        .map(|c| (c.at, c.at + c.len))
        .chain([(data.len(), data.len())]);
    for (start, next) in ends {
        if back.len() != data.len() || back[at..start] != data[at..start] {
            return err("checking the new file failed: it does not restore to the original");
        }
        at = next;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        codec::plain::{Order, Packing},
        layout::Shape,
        lossy,
        preview::Picture,
        restore::restore,
        shrunk::{self, can_be_restored, changed_tags},
        tiff::{
            Tiff,
            writer::{Dir, Value, write},
        },
    };
    use jpeg_encoder::SamplingFactor;

    /// Like a phone's DNG: main directory with metadata, one mosaic picture, one JPEG preview
    pub fn original(le: bool) -> (Vec<u8>, Vec<u16>) {
        let (w, h) = (100, 80);
        let samples: Vec<u16> = (0..w * h)
            .map(|i| ((i % 2 + i / w % 2) * 900 + i * 7919 % 97 + i % w) as u16)
            .collect();
        let mut raw = Dir::default();
        raw.set(NEW_SUBFILE_TYPE, Value::Long(vec![0]));
        raw.set(IMAGE_WIDTH, Value::Long(vec![w as u32]));
        raw.set(IMAGE_LENGTH, Value::Long(vec![h as u32]));
        raw.set(BITS_PER_SAMPLE, Value::Short(vec![12]));
        raw.set(COMPRESSION, Value::Short(vec![7]));
        raw.set(PHOTOMETRIC, Value::Short(vec![32803]));
        raw.set(SAMPLES_PER_PIXEL, Value::Short(vec![1]));
        raw.set(ROWS_PER_STRIP, Value::Long(vec![h as u32]));
        raw.set(CFA_REPEAT, Value::Short(vec![2, 2]));
        raw.set(CFA_PATTERN, Value::Bytes(1, vec![1, 0, 2, 1]));
        raw.set_blocks(
            STRIP_OFFSETS,
            STRIP_BYTE_COUNTS,
            vec![crate::codec::ljpeg::tests::stream(1, w, h, 1, 2, &samples)],
        );

        let rgb = (0..60 * 40).flat_map(|i| [(i % 60) as u8 + 90, 120, 80]);
        let picture = Picture {
            width: 60,
            height: 40,
            rgb: rgb.collect(),
        };
        let mut small = Dir::default();
        small.set(NEW_SUBFILE_TYPE, Value::Long(vec![1]));
        small.set(IMAGE_WIDTH, Value::Long(vec![60]));
        small.set(IMAGE_LENGTH, Value::Long(vec![40]));
        small.set(COMPRESSION, Value::Short(vec![7]));
        small.set(PHOTOMETRIC, Value::Short(vec![6]));
        let jpeg = picture.to_jpeg(9000, SamplingFactor::F_2_2).unwrap();
        small.set_blocks(STRIP_OFFSETS, STRIP_BYTE_COUNTS, vec![jpeg]);

        let mut exif = Dir::default();
        exif.set(33434, Value::Rational(vec![(1, 250)]));
        exif.set(MAKER_NOTE, Value::Bytes(7, (0..200).collect()));
        let mut root = Dir::default();
        root.ascii(MAKE, "Maker");
        root.ascii(MODEL, "Model");
        root.set(SUB_IFDS, Value::Dirs(vec![raw, small]));
        root.set(
            XMP,
            Value::Bytes(1, b"<x:xmpmeta>camera</x:xmpmeta>".to_vec()),
        );
        root.set(EXIF_IFD, Value::Dirs(vec![exif]));
        root.set(DNG_VERSION, Value::Bytes(1, vec![1, 4, 0, 0]));
        (write(&root, le).unwrap(), samples)
    }

    /// Like most phones' DNG: packed in strips, no JPEG, the sensor data in the first list
    pub fn uncompressed(le: bool, bits: u32) -> (Vec<u8>, Vec<u16>) {
        let (w, h, rows) = (99, 70, 16);
        let samples: Vec<u16> = (0..w * h)
            .map(|i| ((i % 2 + i / w % 2) * 200 + i * 7919 % 97 + i % w) as u16)
            .collect();
        let order = match bits {
            16 => Order::Words { le },
            _ => Order::HighFirst,
        };
        let packing = Packing::new(order, bits, w).unwrap();
        let shape = Shape {
            width: w,
            height: rows,
            channels: 1,
        };
        let strips = samples.chunks(w * rows);
        let strips = strips.map(|s| packing.encode(shape, s)).collect();
        let mut root = Dir::default();
        root.set(NEW_SUBFILE_TYPE, Value::Long(vec![0]));
        root.set(IMAGE_WIDTH, Value::Long(vec![w as u32]));
        root.set(IMAGE_LENGTH, Value::Long(vec![h as u32]));
        root.set(BITS_PER_SAMPLE, Value::Short(vec![bits as u16]));
        root.set(COMPRESSION, Value::Short(vec![1]));
        root.set(PHOTOMETRIC, Value::Short(vec![32803]));
        root.set(ROWS_PER_STRIP, Value::Long(vec![rows as u32]));
        root.set(CFA_REPEAT, Value::Short(vec![2, 2]));
        root.set(CFA_PATTERN, Value::Bytes(1, vec![1, 0, 2, 1]));
        root.set_blocks(STRIP_OFFSETS, STRIP_BYTE_COUNTS, strips);
        // Some cameras write this instead of leaving the tag away
        root.set(SUB_IFDS, Value::Long(vec![0]));
        root.set(DNG_VERSION, Value::Bytes(1, vec![1, 4, 0, 0]));
        (write(&root, le).unwrap(), samples)
    }

    #[test]
    fn uncompressed_strips_are_read_exactly() {
        for (le, bits) in [(true, 16), (false, 16), (true, 10), (false, 12)] {
            let (data, samples) = uncompressed(le, bits);
            let raw = read(&data, true).unwrap();
            assert_eq!(raw.samples, samples);
            assert_eq!(raw.proof, Proof::ReencodedIdentical);
        }
        let cut = &uncompressed(true, 16).0[..9000];
        assert!(read(cut, true).is_err());
    }

    #[test]
    fn color_profiles_move_and_a_missing_thumbnail_does_no_harm() {
        let (data, _) = uncompressed(true, 16);
        let (t, first) = Tiff::new(&data).unwrap();
        let mut root = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        // One tag, whose value lies behind the list
        let mut profile = b"IIRC\x08\0\0\0\x01\0".to_vec();
        profile.extend(50936u16.to_le_bytes());
        profile.extend(2u16.to_le_bytes());
        profile.extend(8u32.to_le_bytes());
        profile.extend(26u32.to_le_bytes());
        profile.extend([0; 4]);
        profile.extend(b"Profile\0");
        root.set(
            EXTRA_CAMERA_PROFILES,
            Value::Blocks(vec![profile.clone(), profile.clone()]),
        );
        let mut small = Dir::default();
        small.set(NEW_SUBFILE_TYPE, Value::Long(vec![1]));
        small.set(PHOTOMETRIC, Value::Short(vec![6]));
        small.set(STRIP_OFFSETS, Value::Long(vec![9_000_000]));
        small.set(STRIP_BYTE_COUNTS, Value::Long(vec![5000]));
        root.set(SUB_IFDS, Value::Dirs(vec![small]));
        let data = write(&root, true).unwrap();

        let shrunk = shrink(&data, "a.dng", EncoderSettings::default()).unwrap();
        let again = shrink(
            &edited(&shrunk, b"<x:xmpmeta>edited</x:xmpmeta>"),
            "a.dng",
            EncoderSettings::default(),
        );
        for file in [&shrunk, &again.unwrap()] {
            let (t, first) = Tiff::new(file).unwrap();
            let root = t.ifd(first).unwrap();
            let at = t.ints(&root, EXTRA_CAMERA_PROFILES).unwrap().unwrap();
            assert_eq!(at.len(), 2);
            for at in at {
                assert_eq!(t.bytes(at as usize, profile.len()).unwrap(), profile);
            }
            assert!(restore(file).unwrap().file == data);
        }
    }

    /// The shrunk file with another value for a tag of the sensor data
    fn with_raw_tag(file: &[u8], tag: u16, value: Option<Value>) -> Vec<u8> {
        let (t, first) = Tiff::new(file).unwrap();
        let mut root = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        let raw = match root.get_mut(SUB_IFDS) {
            Some(Value::Dirs(dirs)) => &mut dirs[0],
            _ => &mut root,
        };
        match value {
            Some(value) => raw.set(tag, value),
            None => drop(raw.remove(tag)),
        }
        write(&root, t.le).unwrap()
    }

    #[test]
    fn changed_fixed_tags_are_noticed() {
        // The sensor data in a list of its own, and in the first list
        for data in [original(true).0, uncompressed(false, 12).0] {
            let default = EncoderSettings {
                effort: 1,
                ..EncoderSettings::default()
            };
            let loss = lossy::Settings {
                encoder: default,
                ..lossy::Settings::default()
            };
            let shrunk = shrink(&data, "a.dng", default).unwrap();
            let expected = restore(&shrunk).unwrap();
            assert!(expected.changed_tags.is_empty());
            let small = lossy::shrink(&data, "a.dng", loss).unwrap();

            // Another value, one tag more and one less
            type Change = (u16, fn() -> Option<Value>, &'static str);
            let changes: [Change; 3] = [
                (
                    CFA_PATTERN,
                    || Some(Value::Bytes(1, vec![2, 1, 1, 0])),
                    "CFAPattern",
                ),
                (
                    OPCODE_LIST_2,
                    || Some(Value::Bytes(7, vec![0; 4])),
                    "OpcodeList2",
                ),
                (CFA_REPEAT, || None, "CFARepeatPatternDim"),
            ];
            for (tag, value, name) in changes {
                for file in [&shrunk, &small.file] {
                    assert!(changed_tags(file).unwrap().is_empty());
                    let bad = with_raw_tag(file, tag, value());
                    assert_eq!(changed_tags(&bad).unwrap(), [name]);
                }
                // Not carried on into a new file, but the original still comes back
                let bad = with_raw_tag(&shrunk, tag, value());
                assert!(shrink(&bad, "a.dng", default).is_err());
                assert!(lossy::shrink(&bad, "a.dng", loss).is_err());
                if value().is_some() {
                    let back = restore(&bad).unwrap();
                    assert!(back.file == expected.file);
                    assert_eq!(back.changed_tags, [name]);
                }
            }
            // Other tags may change, and packing again with other tiles is fine
            let changed = edited(&shrunk, b"<x:xmpmeta>edited</x:xmpmeta>");
            let tiles = EncoderSettings {
                tile: 128,
                ..default
            };
            let again = shrink(&changed, "a.dng", tiles).unwrap();
            assert!(changed_tags(&again).unwrap().is_empty());
        }
    }

    #[test]
    fn no_jpeg_gives_no_preview() {
        for (le, bits) in [(true, 16), (false, 12)] {
            let (data, samples) = uncompressed(le, bits);
            let small = EncoderSettings {
                tile: 128,
                ..EncoderSettings::default()
            };
            // One tile for all, and several
            for (data, settings) in [(&data, EncoderSettings::default()), (&data, small)] {
                let shrunk = shrink(data, "a.dng", settings).unwrap();
                let (t, first) = Tiff::new(&shrunk).unwrap();
                let root = t.ifd(first).unwrap();
                assert!(root.get(SUB_IFDS).is_none());
                assert_eq!(t.int(&root, NEW_SUBFILE_TYPE).unwrap(), Some(0));
                assert_eq!(read(&shrunk, false).unwrap().samples, samples);
                assert!(shrunk::preview(&shrunk).unwrap().is_none());
                // Nothing at all may differ
                let back = restore(&shrunk).unwrap();
                assert!(back.file == *data && !back.preview_missing);

                let changed = edited(&shrunk, b"<x:xmpmeta>edited</x:xmpmeta>");
                for settings in [settings, EncoderSettings::default()] {
                    let again = shrink(&changed, "b.dng", settings).unwrap();
                    let back = restore(&again).unwrap();
                    assert!(back.file == *data);
                    assert_eq!(back.xmp.unwrap(), b"<x:xmpmeta>edited</x:xmpmeta>");
                }
            }
        }
    }

    /// The same shrunk file after another program changed its XMP
    fn edited(shrunk: &[u8], xmp: &[u8]) -> Vec<u8> {
        let (t, first) = Tiff::new(shrunk).unwrap();
        let mut out = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        out.set(XMP, Value::Bytes(1, xmp.to_vec()));
        write(&out, t.le).unwrap()
    }

    #[test]
    fn original_comes_back() {
        for le in [true, false] {
            let (data, samples) = original(le);
            let shrunk = shrink(&data, "a.dng", EncoderSettings::default()).unwrap();
            assert!(is_shrunk(&shrunk).unwrap() && !is_shrunk(&data).unwrap());
            assert_eq!(read(&shrunk, false).unwrap().samples, samples);
            let back = restore(&shrunk).unwrap();
            let sealed = kept(&shrunk).unwrap();
            assert_eq!(sealed.file_name, "a.dng");
            assert!(back.xmp.is_none() && !back.preview_missing);
            // Only the preview may differ
            let cut = sealed.cuts.iter().find(|c| c.kind == Kind::Preview);
            let cut = cut.unwrap();
            assert_eq!(back.file.len(), data.len());
            assert_eq!(back.file[..cut.at], data[..cut.at]);
            assert_eq!(back.file[cut.at + cut.len..], data[cut.at + cut.len..]);
        }
    }

    #[test]
    fn repack_keeps_edits_and_original() {
        let shrunk = shrink(&original(true).0, "a.dng", EncoderSettings::default()).unwrap();
        let first = restore(&shrunk).unwrap();
        let changed = edited(&shrunk, b"<x:xmpmeta>edited</x:xmpmeta>");
        for file in [
            shrink(&changed, "b.dng", EncoderSettings::default()).unwrap(),
            changed,
        ] {
            let back = restore(&file).unwrap();
            assert_eq!(back.file, first.file);
            assert_eq!(back.xmp.unwrap(), b"<x:xmpmeta>edited</x:xmpmeta>");
        }
    }

    #[test]
    fn one_way_file_is_not_restored() {
        let (data, samples) = original(true);
        let shrunk = shrink(&data, "a.dng", EncoderSettings::default()).unwrap();
        assert!(can_be_restored(&shrunk).unwrap());
        // The same file as if its sensor data could only be read
        let mut sealed = kept(&shrunk).unwrap();
        sealed.cuts.iter_mut().for_each(|c| c.kind = Kind::Gone);
        let (t, first) = Tiff::new(&shrunk).unwrap();
        let mut out = Dir::load(&t, &t.ifd(first).unwrap()).unwrap();
        out.set(
            DNG_PRIVATE_DATA,
            Value::Bytes(1, sealed.to_bytes().unwrap()),
        );
        let one_way = write(&out, t.le).unwrap();
        let again = shrink(&one_way, "b.dng", EncoderSettings::default()).unwrap();
        for file in [one_way, again] {
            assert!(!can_be_restored(&file).unwrap());
            assert!(
                restore(&file)
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("can't be restored")
            );
            assert_eq!(read(&file, false).unwrap().samples, samples);
        }
    }

    #[test]
    fn damage_is_an_error() {
        let shrunk = shrink(&original(true).0, "a.dng", EncoderSettings::default()).unwrap();
        let (t, first) = Tiff::new(&shrunk).unwrap();
        let root = t.ifd(first).unwrap();
        let sealed = root.get(DNG_PRIVATE_DATA).unwrap();
        let at = sealed.offset + sealed.count / 2;
        let mut bad = shrunk.clone();
        bad[at] ^= 1;
        assert!(restore(&bad).is_err());
        let mut without = Dir::load(&t, &root).unwrap();
        without.remove(DNG_PRIVATE_DATA);
        assert!(restore(&write(&without, t.le).unwrap()).is_err());
        assert!(
            shrink(
                &original(true).0[..5000],
                "a.dng",
                EncoderSettings::default()
            )
            .is_err()
        );
    }

    #[test]
    fn several_frames_are_refused() {
        // A second list in the chain of main lists: the tags of the raw image once more
        let (mut data, _) = original(true);
        let (t, first) = Tiff::new(&data).unwrap();
        let root = t.ifd(first).unwrap();
        let raw = t.ints(&root, SUB_IFDS).unwrap().unwrap()[0];
        let next = first + 2 + 12 * root.entries.len();
        data[next..next + 4].copy_from_slice(&raw.to_le_bytes());
        for e in [
            read(&data, false).err().unwrap(),
            shrink(&data, "a.dng", EncoderSettings::default())
                .err()
                .unwrap(),
        ] {
            assert!(e.to_string().contains("2 raw images"), "{e}");
        }
        // A position outside the file ends the chain
        data[next..next + 4].fill(0xff);
        assert!(read(&data, false).is_ok());
        // A chain that leads back to its start
        data[next..next + 4].copy_from_slice(&(first as u32).to_le_bytes());
        assert!(read(&data, false).is_err());
    }
}
