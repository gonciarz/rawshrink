//! What a DNG needs to know about a camera and its own files don't say. The cameras are in tables, one file for
//! each maker; there is no code for single cameras, and one that isn't in a table is refused.
//!
//! Matrices, borders and white levels are from dcraw, if the table doesn't say something else. The crop is where the
//! camera's own JPEG lies in the frame, measured on photos, or what the camera writes about it.

use crate::{
    Result, err,
    raw::Raw,
    tiff::{
        tags::*,
        writer::{DngTags, Value},
    },
};

mod canon;
mod fujifilm;
mod nikon;
mod olympus;
mod panasonic;
mod pentax;
mod samsung;

/// Name of the maker for the DNG, start of the name in the camera's files, models
const MAKERS: &[(&str, &str, &[Camera])] = &[
    ("Canon", "Canon", canon::CAMERAS),
    ("Fujifilm", "FUJIFILM", fujifilm::CAMERAS),
    ("Nikon", "NIKON", nikon::CAMERAS),
    ("Olympus", "OLYMPUS", olympus::CAMERAS),
    ("OM System", "OM Digital", olympus::CAMERAS),
    ("Panasonic", "Panasonic", panasonic::CAMERAS),
    ("Pentax", "PENTAX", pentax::CAMERAS),
    ("Pentax", "RICOH", pentax::CAMERAS),
    ("Samsung", "SAMSUNG", samsung::CAMERAS),
];

/// Left, top, width, height
pub type Area = (u32, u32, u32, u32);

struct Camera {
    /// Model as the camera writes it
    model: &'static str,
    /// From XYZ to the camera's colors, for daylight (D65), times 10000
    color_matrix: [i32; 9],
    /// White level of photos with so many bits, if it isn't the largest number
    white: Option<(u32, u32)>,
    /// Only for sizes whose file doesn't say which part is shown, or says it wrongly
    frames: &'static [Frame],
}

/// Places in one size of stored frame
struct Frame {
    size: (usize, usize),
    /// Left, top, right and bottom end of the columns and rows that got light
    light: (u32, u32, u32, u32),
    crop: Area,
}

const fn frame(size: (usize, usize), light: (u32, u32, u32), crop: Area) -> Frame {
    let light = (light.0, 0, light.1, light.2);
    Frame { size, light, crop }
}

/// A frame of which all is shown that got light
const fn area(size: (usize, usize), crop: Area) -> Frame {
    let light = (crop.0, crop.1, crop.0 + crop.2, crop.1 + crop.3);
    Frame { size, light, crop }
}

const fn camera(model: &'static str, color_matrix: [i32; 9], frames: &'static [Frame]) -> Camera {
    Camera {
        model,
        color_matrix,
        white: None,
        frames,
    }
}

impl Camera {
    const fn white_14(self, white: u32) -> Self {
        Camera {
            white: Some((14, white)),
            ..self
        }
    }

    const fn white_12(self, white: u32) -> Self {
        Camera {
            white: Some((12, white)),
            ..self
        }
    }
}

const D65: u16 = 21;

/// The shown part as the file has it, inside a slightly larger one that begins with a whole mosaic
fn from_file(shown: Area, raw: &Raw) -> Option<Frame> {
    let (x, y, w, h) = shown;
    let (right, bottom) = (x.checked_add(w)?, y.checked_add(h)?);
    let [rows, columns, ..] = raw.cfa[..] else {
        return None;
    };
    let fits = right as usize <= raw.width && bottom as usize <= raw.height;
    (fits && w > 0 && h > 0 && rows > 0 && columns > 0).then(|| Frame {
        size: (raw.width, raw.height),
        light: (x - x % columns, y - y % rows, right, bottom),
        crop: shown,
    })
}

/// Add what the table knows about the camera to the tags, and which part of the frame is shown
pub fn add_to(
    tags: &mut DngTags,
    make: &str,
    model: &str,
    raw: &Raw,
    shown: Option<Area>,
) -> Result<()> {
    let (width, height) = (raw.width, raw.height);
    let maker = MAKERS.iter().find(|(_, start, _)| make.starts_with(start));
    let camera = maker.and_then(|(_, _, cameras)| cameras.iter().find(|c| c.model == model));
    let (Some((maker, start, _)), Some(camera)) = (maker, camera) else {
        return err(format!("no color data for {model:?}"));
    };
    let known = camera.frames.iter().find(|f| f.size == (width, height));
    let stated = shown.and_then(|area| from_file(area, raw));
    let Some(frame) = known.or(stated.as_ref()) else {
        return err(format!(
            "photos of {width}x{height} pixels from {model:?} are not supported yet"
        ));
    };
    let (main, dir) = (&mut tags.main, &mut tags.raw);
    let name = model.strip_prefix(start).unwrap_or(model).trim_start();
    main.ascii(UNIQUE_CAMERA_MODEL, &format!("{maker} {name}"));
    let matrix = camera.color_matrix.map(|v| (v, 10000)).to_vec();
    main.set(COLOR_MATRIX_1, Value::Signed(matrix));
    main.set(CALIBRATION_ILLUMINANT_1, Value::Short(vec![D65]));
    dir.set(CFA_PLANE_COLOR, Value::Bytes(1, vec![0, 1, 2]));
    dir.set(CFA_LAYOUT, Value::Short(vec![1]));
    if let Some((bits, white)) = camera.white
        && bits == raw.bits
    {
        dir.set(WHITE_LEVEL, Value::Long(vec![white]));
    }
    let (left, top, right, bottom) = frame.light;
    let (x, y, w, h) = frame.crop;
    dir.set(ACTIVE_AREA, Value::Long(vec![top, left, bottom, right]));
    dir.set(DEFAULT_CROP_ORIGIN, Value::Long(vec![x - left, y - top]));
    dir.set(DEFAULT_CROP_SIZE, Value::Long(vec![w, h]));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_makes_sense() {
        let cameras: Vec<&Camera> = MAKERS
            .iter()
            .filter(|(_, start, _)| !["RICOH", "OM Digital"].contains(start))
            .flat_map(|(_, _, cameras)| cameras.iter())
            .collect();
        for (i, c) in cameras.iter().enumerate() {
            assert!(
                cameras[..i].iter().all(|o| o.model != c.model),
                "{}",
                c.model
            );
            // The gains for white in daylight: red and blue get less light than green
            let gain = |row: usize| {
                let m = &c.color_matrix[3 * row..3 * row + 3];
                f64::from(m[0]) * 0.9505 + f64::from(m[1]) + f64::from(m[2]) * 1.089
            };
            for color in [0, 2] {
                let gain = gain(1) / gain(color);
                assert!((1.0..3.5).contains(&gain), "{} {gain}", c.model);
            }
            for f in c.frames {
                let (left, top, right, bottom) = f.light;
                let (x, y, w, h) = f.crop;
                // An odd start would shift the colors of the mosaic
                assert_eq!((left % 2, top % 2), (0, 0), "{}", c.model);
                assert!(right as usize <= f.size.0 && bottom as usize <= f.size.1);
                assert!(
                    x >= left && y >= top && x + w <= right && y + h <= bottom,
                    "{}",
                    c.model
                );
            }
        }
    }

    #[test]
    fn shown_part_begins_with_a_whole_mosaic() {
        let raw = |size: u32| Raw {
            width: 100,
            height: 80,
            cfa: vec![size, size],
            ..Raw::default()
        };
        let frame = from_file((13, 7, 60, 50), &raw(6)).unwrap();
        assert_eq!(frame.light, (12, 6, 73, 57));
        let frame = from_file((13, 7, 60, 50), &raw(2)).unwrap();
        assert_eq!(frame.light, (12, 6, 73, 57));
        assert!(from_file((41, 0, 60, 50), &raw(2)).is_none());
        assert!(from_file((u32::MAX, 0, 60, 50), &raw(2)).is_none());
        assert!(from_file((0, 0, 0, 50), &raw(2)).is_none());
    }
}
