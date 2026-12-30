//! Previews: from the camera's JPEG to a JPEG XL of the same size and back.

use gamut_core::{Dimensions, EncodeImage, ImageRef, Rgb8};
use gamut_jxl::{Container, Distance, Effort, JxlEncoder};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

use crate::{Result, err};

/// Quality in a lossless file, where the preview is all that is left of the camera's JPEG
pub const FINE: f32 = 1.0;
/// Quality in a lossy file, a little softer at 200 %
pub const SMALL: f32 = 2.0;

/// 8-bit RGB
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Space {
    Srgb,
    DisplayP3,
    AdobeRgb,
}

/// Bytes of a JPEG up to the end of what programs and cameras put before the picture
pub fn head_len(jpeg: &[u8]) -> usize {
    let mut at = 2;
    while let Some([0xff, 0xe0..=0xef, high, low]) = jpeg.get(at..at + 4) {
        at += 2 + usize::from(u16::from_be_bytes([*high, *low]));
    }
    at.min(jpeg.len())
}

/// Decode a JPEG; the color space comes from its profile, sRGB if it has none
pub fn from_jpeg(d: &[u8]) -> Result<(Picture, Space)> {
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(d));
    let rgb = decoder
        .decode()
        .map_err(|e| format!("preview can't be read: {e:?}"))?;
    let Some(info) = decoder.info() else {
        return err("preview has no size");
    };
    let (width, height) = (info.width as usize, info.height as usize);
    if width == 0 || height == 0 || rgb.len() != width * height * 3 {
        return err("preview is not a color picture");
    }
    let space = decoder
        .icc_profile()
        .map_or(Space::Srgb, |icc| profile_space(&icc));
    Ok((Picture { width, height, rgb }, space))
}

/// Tell the common spaces apart by the red primary of the profile
fn profile_space(icc: &[u8]) -> Space {
    let number = |at: usize| {
        icc.get(at..at + 4)
            .map(|b| i32::from_be_bytes(b.try_into().unwrap()))
    };
    for i in 0..number(128).unwrap_or(0).clamp(0, 100) as usize {
        let at = 132 + 12 * i;
        if icc.get(at..at + 4) == Some(b"rXYZ") {
            let Some(x) = number(at + 4).and_then(|p| number(p as usize + 8)) else {
                break;
            };
            return match x as f32 / 65536.0 {
                x if (x - 0.515).abs() < 0.01 => Space::DisplayP3,
                x if (x - 0.610).abs() < 0.01 => Space::AdobeRgb,
                _ => Space::Srgb,
            };
        }
    }
    Space::Srgb
}

const P3_TO_SRGB: [[f32; 3]; 3] = [
    [1.22494, -0.22494, 0.0],
    [-0.04206, 1.04206, 0.0],
    [-0.01964, -0.07864, 1.09828],
];
const ADOBE_TO_SRGB: [[f32; 3]; 3] = [
    [1.39836, -0.39836, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, -0.04293, 1.04293],
];
const SRGB_TO_ADOBE: [[f32; 3]; 3] = [
    [0.71513, 0.28487, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.04116, 0.95884],
];
const ADOBE_GAMMA: f32 = 563.0 / 256.0;

fn srgb_decode(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_encode(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

impl Picture {
    pub fn into_srgb(self, space: Space) -> Self {
        match space {
            Space::Srgb => self,
            Space::DisplayP3 => self.convert(srgb_decode, &P3_TO_SRGB, srgb_encode),
            Space::AdobeRgb => self.convert(|v| v.powf(ADOBE_GAMMA), &ADOBE_TO_SRGB, srgb_encode),
        }
    }

    pub fn srgb_to_adobe(self) -> Self {
        self.convert(srgb_decode, &SRGB_TO_ADOBE, |v| v.powf(1.0 / ADOBE_GAMMA))
    }

    fn convert(
        mut self,
        decode: impl Fn(f32) -> f32,
        m: &[[f32; 3]; 3],
        encode: impl Fn(f32) -> f32,
    ) -> Self {
        let linear: Vec<f32> = (0..256).map(|v| decode(v as f32 / 255.0)).collect();
        let coded: Vec<u8> = (0..=4096)
            .map(|v| {
                (encode(v as f32 / 4096.0) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8
            })
            .collect();
        for p in self.rgb.as_chunks_mut::<3>().0 {
            let v = p.map(|c| linear[c as usize]);
            for (out, row) in p.iter_mut().zip(m) {
                let sum = row[0] * v[0] + row[1] * v[1] + row[2] * v[2];
                *out = coded[(sum.clamp(0.0, 1.0) * 4096.0).round() as usize];
            }
        }
        self
    }

    /// Exactly this size. Averages on the way down, so that fine detail doesn't turn into patterns
    pub fn resized(self, width: usize, height: usize) -> Self {
        self.reduced(width.max(height)).enlarged(width, height)
    }

    /// Make it fit into `side`; a smaller picture stays as it is
    fn reduced(self, side: usize) -> Self {
        let long = self.width.max(self.height);
        if long <= side {
            return self;
        }
        let scale = |v: usize| ((v * side + long / 2) / long).max(1);
        let (nw, nh) = (scale(self.width), scale(self.height));
        let mut rgb = Vec::with_capacity(nw * nh * 3);
        for y in 0..nh {
            let ys = y * self.height / nh..((y + 1) * self.height).div_ceil(nh);
            for x in 0..nw {
                let xs = x * self.width / nw..((x + 1) * self.width).div_ceil(nw);
                let n = (ys.len() * xs.len()) as u32;
                let mut sum = [n / 2; 3];
                for row in ys.clone() {
                    let from = row * self.width;
                    let part = &self.rgb[(from + xs.start) * 3..(from + xs.end) * 3];
                    for p in part.as_chunks::<3>().0 {
                        for (s, v) in sum.iter_mut().zip(p) {
                            *s += *v as u32;
                        }
                    }
                }
                rgb.extend(sum.map(|s| (s / n) as u8));
            }
        }
        Self {
            width: nw,
            height: nh,
            rgb,
        }
    }

    /// Exactly this size, linear between the pixels
    fn enlarged(self, nw: usize, nh: usize) -> Self {
        if (nw, nh) == (self.width, self.height) {
            return self;
        }
        // Neighbours of each new position and the weight of the second in 1/256
        let steps = |new: usize, old: usize| -> Vec<(usize, usize, u32)> {
            (0..new)
                .map(|i| {
                    let at = ((2 * i + 1) * old * 128 / new).saturating_sub(128);
                    let first = (at / 256).min(old - 1);
                    (first, (first + 1).min(old - 1), (at % 256) as u32)
                })
                .collect()
        };
        let xs = steps(nw, self.width);
        let mut rgb = Vec::with_capacity(nw * nh * 3);
        for (y0, y1, fy) in steps(nh, self.height) {
            for (x0, x1, fx) in &xs {
                for c in 0..3 {
                    let v = |y: usize, x: usize| self.rgb[(y * self.width + x) * 3 + c] as u32;
                    let top = v(y0, *x0) * (256 - fx) + v(y0, *x1) * fx;
                    let low = v(y1, *x0) * (256 - fx) + v(y1, *x1) * fx;
                    rgb.push(((top * (256 - fy) + low * fy + (1 << 15)) >> 16) as u8);
                }
            }
        }
        Self {
            width: nw,
            height: nh,
            rgb,
        }
    }

    /// Standalone JPEG XL file, sRGB. `distance`: `FINE` or `SMALL`
    pub fn to_jxl(&self, distance: f32) -> Result<Vec<u8>> {
        let size = Dimensions::new(self.width as u32, self.height as u32)?;
        // Higher efforts take ten times as long for the same size and hardly a better picture
        let encoder = JxlEncoder::lossy(Distance::new(distance)?)
            .with_effort(Effort::Falcon)
            .with_container(Container::IsoBmff);
        Ok(encoder.encode_to_vec(ImageRef::<Rgb8>::new(&self.rgb, size)?)?)
    }

    pub fn from_jxl(d: &[u8]) -> Result<Self> {
        let image = jxl_oxide::JxlImage::builder()
            .read(std::io::Cursor::new(d))
            .map_err(|e| format!("JPEG XL preview: {e}"))?;
        let frame = image
            .render_frame(0)
            .map_err(|e| format!("JPEG XL preview: {e}"))?;
        let mut stream = frame.stream();
        let (width, height) = (stream.width() as usize, stream.height() as usize);
        if stream.channels() != 3 {
            return err("JPEG XL preview is not a color picture");
        }
        let mut rgb = vec![0u8; width * height * 3];
        if stream.write_to_buffer(&mut rgb) != rgb.len() {
            return err("JPEG XL preview is incomplete");
        }
        Ok(Self { width, height, rgb })
    }

    /// JPEG of at most `room` bytes, filled up with zeros
    pub fn to_jpeg(&self, room: usize, sampling: SamplingFactor) -> Result<Vec<u8>> {
        let (w, h) = (u16::try_from(self.width)?, u16::try_from(self.height)?);
        for quality in [92, 85, 75, 60, 40, 20, 5] {
            let mut out = Vec::new();
            let mut encoder = Encoder::new(&mut out, quality);
            encoder.set_sampling_factor(sampling);
            encoder
                .encode(&self.rgb, w, h, ColorType::Rgb)
                .map_err(|e| format!("preview: {e}"))?;
            if out.len() <= room {
                out.resize(room, 0);
                return Ok(out);
            }
        }
        err("the new preview does not fit into the space of the original one")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Picture {
        let rgb = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                [
                    (40 + x * 150 / width) as u8,
                    (60 + y * 120 / height) as u8,
                    90,
                ]
            })
            .collect();
        Picture { width, height, rgb }
    }

    fn worst(a: &Picture, b: &Picture) -> u8 {
        assert_eq!((a.width, a.height), (b.width, b.height));
        let pairs = a.rgb.iter().zip(&b.rgb);
        pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    }

    fn mean(a: &Picture, b: &Picture) -> f64 {
        let pairs = a.rgb.iter().zip(&b.rgb);
        pairs.map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.rgb.len() as f64
    }

    #[test]
    fn size_changes_keep_the_picture() {
        let p = picture(601, 400);
        let small = p.clone().reduced(200);
        assert_eq!((small.width, small.height), (200, 133));
        assert!(worst(&p, &small.enlarged(601, 400)) <= 2);
        assert_eq!(p.clone().reduced(700).rgb, p.rgb);
    }

    #[test]
    fn jxl_and_jpeg_round_trip() {
        let p = picture(300, 200);
        let jxl = p.to_jxl(FINE).unwrap();
        assert_eq!(&jxl[4..8], b"JXL ");
        let back = Picture::from_jxl(&jxl).unwrap();
        assert!(mean(&p, &back) < 1.5 && worst(&p, &back) <= 12);
        let jpeg = p.to_jpeg(50000, SamplingFactor::F_2_2).unwrap();
        assert_eq!(jpeg.len(), 50000);
        let (back, space) = from_jpeg(&jpeg).unwrap();
        assert_eq!(space, Space::Srgb);
        assert!(worst(&p, &back) <= 8);
        assert!(p.to_jpeg(100, SamplingFactor::F_2_2).is_err());
    }

    #[test]
    fn colors_survive_adobe_rgb() {
        let p = picture(100, 100);
        let back = p.clone().srgb_to_adobe().into_srgb(Space::AdobeRgb);
        // 8-bit rounding in Adobe RGB grows on the way back, most in dark red under green
        assert!(mean(&p, &back) < 1.0 && worst(&p, &back) <= 3);
        // Grey is grey in every space
        let grey = Picture {
            width: 1,
            height: 1,
            rgb: vec![128; 3],
        };
        assert_eq!(grey.clone().into_srgb(Space::DisplayP3).rgb, [128; 3]);
        let g = grey.into_srgb(Space::AdobeRgb).rgb;
        assert!(g[0] == g[1] && g[1] == g[2]);
    }
}
