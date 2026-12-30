//! From a shrunk DNG back to the original format.

use std::ops::Range;

use jpeg_encoder::SamplingFactor;

use crate::{
    Result,
    container::{self, Sensor},
    err,
    preview::Picture,
    raw::{Proof, Raw},
    read::{decode, read},
    sealed::{Cut, Kind, Sealed},
    shrunk::{changed_tags, preview_in, sealed, xmp as xmp_of},
    tiff::{Ifd, Tiff},
};

pub struct Restored {
    /// The original: sensor data and metadata are identical, previews are made anew
    pub file: Vec<u8>,
    /// XMP that was added or changed after shrinking
    pub xmp: Option<Vec<u8>>,
    /// The new previews are grey because the shrunk file has none that can be read
    pub preview_missing: bool,
    /// Tags of the shrunk file that another program changed, see `changed_tags`. The original doesn't depend on them.
    pub changed_tags: Vec<String>,
}

pub fn restore(data: &[u8]) -> Result<Restored> {
    let (t, first) = Tiff::new(data)?;
    let root = t.ifd(first)?;
    let sealed = sealed(&t, &root)?;
    if sealed.compressed_sha256.is_some() {
        return err(format!(
            "{:?} can't be restored: this is a lossy file",
            sealed.file_name
        ));
    }
    if sealed.one_way() {
        return err(format!(
            "{:?} can't be restored: rawshrink can read its kind of sensor data, but not write it",
            sealed.file_name
        ));
    }
    let raw = read(data, false)?;
    Ok(Restored {
        changed_tags: changed_tags(data)?,
        ..rebuild(&t, &root, sealed, &raw)?
    })
}

/// `restore` with the sensor data already decoded
pub(crate) fn restore_decoded(data: &[u8], raw: &Raw) -> Result<Restored> {
    let (t, first) = Tiff::new(data)?;
    let root = t.ifd(first)?;
    rebuild(&t, &root, sealed(&t, &root)?, raw)
}

fn rebuild(t: &Tiff, root: &Ifd, sealed: Sealed, raw: &Raw) -> Result<Restored> {
    if raw.digest() != sealed.samples_sha256 {
        return err("the sensor data does not have the checksum of the original");
    }

    let mut file = sealed.frame();
    let mut picture = None;
    let mut preview_missing = false;
    for cut in &sealed.cuts {
        let new = match cut.kind {
            Kind::Sensor => {
                let mut new = sensor(&file, cut, raw)?;
                // The last byte is among the kept ones if the camera filled it in its own way
                if new.len() == cut.len + 1 {
                    new.pop();
                }
                new
            }
            Kind::Gone => return err("a part of the original is gone"),
            Kind::Preview => {
                let picture = picture.get_or_insert_with(|| {
                    preview_in(t, root).unwrap_or_else(|_| {
                        preview_missing = true;
                        Picture {
                            width: 1,
                            height: 1,
                            rgb: vec![128; 3],
                        }
                    })
                });
                let mut p = picture
                    .clone()
                    .resized(cut.width as usize, cut.height as usize);
                let mut sampling = SamplingFactor::F_2_2;
                if cut.adobe_rgb {
                    p = p.srgb_to_adobe();
                }
                if raw.channels == 1 {
                    sampling = SamplingFactor::F_2_1;
                }
                p.to_jpeg(cut.len, sampling)?
            }
        };
        if new.len() != cut.len {
            return err("a rebuilt part does not have the length of the original");
        }
        file[cut.at..cut.at + cut.len].copy_from_slice(&new);
    }

    // Read the result like any original and check it against the shrunk file
    let Some(cut) = sealed.cuts.iter().find(|c| c.kind == Kind::Sensor) else {
        return err("the sealed metadata names no sensor data");
    };
    let back = decode(&file, &frame_with(&file, cut)?, true)?;
    if back.proof != Proof::ReencodedIdentical || back.digest() != sealed.samples_sha256 {
        return err("checking the restored file failed");
    }

    let xmp = xmp_of(t, root)?;
    let (o, first) = Tiff::new(&file)?;
    let xmp = xmp.filter(|x| xmp_of(&o, &o.ifd(first).unwrap_or_default()).ok() != Some(Some(x)));
    let xmp = xmp.map(<[u8]>::to_vec);
    Ok(Restored {
        file,
        xmp,
        preview_missing,
        changed_tags: Vec::new(),
    })
}

/// Code the samples as the rest of the original describes it
fn sensor(file: &[u8], cut: &Cut, raw: &Raw) -> Result<Vec<u8>> {
    let sensor = frame_with(file, cut)?;
    let (layout, original) = (&sensor.layout, &sensor.layout.parts[..]);
    let [part] = original else {
        return err("sensor data in several strips or tiles can't be restored yet");
    };
    let Some(original) = file.get(part.clone()) else {
        return err("the original's sensor data lies outside the file");
    };
    sensor.codec.encode(original, layout.frame, &raw.samples)
}

/// The frame of the original whose sensor data was cut out. Older versions also shrank files
/// with several frames; the others are among the kept bytes.
fn frame_with(file: &[u8], cut: &Cut) -> Result<Sensor> {
    let original = container::open(file)?;
    for i in 0..original.frames() {
        let sensor = original.sensor(i)?;
        let holds = |p: &Range<usize>| p.start <= cut.at && cut.at + cut.len <= p.end;
        if sensor.layout.parts.iter().any(holds) {
            return Ok(sensor);
        }
    }
    err("the sealed metadata doesn't fit the original's sensor data")
}
