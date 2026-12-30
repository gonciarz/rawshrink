//! The original file without sensor data and previews, as `restore` needs it.
//! Stored in the DNG tag DNGPrivateData. All numbers are big-endian:
//!
//! ```text
//! "rawshrink\0", version u16: 1, or 2 for files with lossy sensor data
//! length of the original file u64, its SHA-256, SHA-256 of the original's sensor samples
//! only version 2: SHA-256 of the new file's compressed sensor data, see docs/CHECKSUM.md
//! length of the file name u16, name (UTF-8)
//! number of cuts u16, for each: kind u8, flags u8, position u64, length u64, width u32, height u32
//! length of the kept bytes u64, the kept bytes (zlib)
//! number of fixed tags u16, for each: tag u16, SHA-256 of its value or zeros if absent, see fixed.rs
//! SHA-256 of everything above
//! ```
//!
//! Versions before 0.5.0 don't write the fixed tags, and skip them when they read a file.
//! Kinds: 0 sensor data, 1 preview, 2 gone for good (versions up to 0.3.0 refuse files with it).

use std::io::{Read, Write};

use sha2::{Digest, Sha256};

use crate::{Result, err, fixed::Print};

pub const NAME: &[u8] = b"rawshrink\0";
const LOSSLESS: u16 = 1;
const LOSSY: u16 = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Coded sensor data
    Sensor,
    /// A JPEG preview of the given size
    Preview,
    /// Sensor data or a preview that rawshrink can't make again: the original can't come back
    Gone,
}

/// Bytes of the original that are not kept
#[derive(Clone, PartialEq, Debug)]
pub struct Cut {
    pub kind: Kind,
    /// The preview has the colors of Adobe RGB without saying so
    pub adobe_rgb: bool,
    pub at: usize,
    pub len: usize,
    pub width: u32,
    pub height: u32,
}

#[derive(PartialEq, Debug)]
pub struct Sealed {
    pub file_name: String,
    pub file_len: usize,
    pub file_sha256: [u8; 32],
    pub samples_sha256: [u8; 32],
    /// Only in lossy files: checksum of their own sensor data, as `lossy::digest` makes it
    pub compressed_sha256: Option<[u8; 32]>,
    /// In ascending order, not overlapping
    pub cuts: Vec<Cut>,
    pub kept: Vec<u8>,
    /// What must not change in the new file, empty in files of older versions
    pub fixed: Vec<Print>,
}

impl Sealed {
    pub fn new(
        original: &[u8],
        file_name: &str,
        samples_sha256: [u8; 32],
        mut cuts: Vec<Cut>,
    ) -> Result<Self> {
        cuts.sort_by_key(|c| c.at);
        check(&cuts, original.len())?;
        let mut kept = Vec::new();
        let mut at = 0;
        for c in &cuts {
            kept.extend_from_slice(&original[at..c.at]);
            at = c.at + c.len;
        }
        kept.extend_from_slice(&original[at..]);
        Ok(Self {
            file_name: file_name.into(),
            file_len: original.len(),
            file_sha256: Sha256::digest(original).into(),
            samples_sha256,
            compressed_sha256: None,
            cuts,
            kept,
            fixed: Vec::new(),
        })
    }

    /// The original can't be restored
    pub fn one_way(&self) -> bool {
        self.cuts.iter().any(|c| c.kind == Kind::Gone)
    }

    /// The original file with zeros in place of the cuts
    pub fn frame(&self) -> Vec<u8> {
        let mut out = vec![0; self.file_len];
        let (mut at, mut from) = (0, 0);
        let end = [(self.file_len, 0)];
        for (cut, len) in self.cuts.iter().map(|c| (c.at, c.len)).chain(end) {
            let n = cut - at;
            out[at..cut].copy_from_slice(&self.kept[from..from + n]);
            from += n;
            at = cut + len;
        }
        out
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut o = NAME.to_vec();
        let version = match self.compressed_sha256 {
            None => LOSSLESS,
            Some(_) => LOSSY,
        };
        o.extend(version.to_be_bytes());
        o.extend((self.file_len as u64).to_be_bytes());
        o.extend(self.file_sha256);
        o.extend(self.samples_sha256);
        o.extend(self.compressed_sha256.iter().flatten());
        o.extend(u16::try_from(self.file_name.len())?.to_be_bytes());
        o.extend(self.file_name.as_bytes());
        o.extend(u16::try_from(self.cuts.len())?.to_be_bytes());
        for c in &self.cuts {
            o.extend([c.kind as u8, c.adobe_rgb as u8]);
            o.extend((c.at as u64).to_be_bytes());
            o.extend((c.len as u64).to_be_bytes());
            o.extend(c.width.to_be_bytes());
            o.extend(c.height.to_be_bytes());
        }
        o.extend((self.kept.len() as u64).to_be_bytes());
        let mut z = flate2::write::ZlibEncoder::new(o, flate2::Compression::best());
        z.write_all(&self.kept)?;
        let mut o = z.finish()?;
        if !self.fixed.is_empty() {
            o.extend(u16::try_from(self.fixed.len())?.to_be_bytes());
            for (tag, print) in &self.fixed {
                o.extend(tag.to_be_bytes());
                o.extend(print);
            }
        }
        let sum = Sha256::digest(&o);
        o.extend(sum);
        Ok(o)
    }

    /// `None` if the data is not from rawshrink
    pub fn from_bytes(d: &[u8]) -> Result<Option<Self>> {
        if !d.starts_with(NAME) {
            return Ok(None);
        }
        // Editors may add a padding byte
        let sealed = [d.len(), d.len() - 1].into_iter().find_map(|n| {
            let (body, sum) = d.get(..n)?.split_at_checked(n.checked_sub(32)?)?;
            (Sha256::digest(body)[..] == *sum).then_some(body)
        });
        let Some(d) = sealed else {
            return err("the sealed original metadata is damaged");
        };
        let mut r = &d[NAME.len()..];
        let version = u16::from_be_bytes(take(&mut r)?);
        if version != LOSSLESS && version != LOSSY {
            return err("this file was made by a newer rawshrink");
        }
        let file_len = usize::try_from(u64::from_be_bytes(take(&mut r)?))?;
        let file_sha256 = take(&mut r)?;
        let samples_sha256 = take(&mut r)?;
        let compressed_sha256 = match version {
            LOSSY => Some(take(&mut r)?),
            _ => None,
        };
        let n = u16::from_be_bytes(take(&mut r)?) as usize;
        let Some((name, rest)) = r.split_at_checked(n) else {
            return err("the sealed original metadata is cut short");
        };
        r = rest;
        let mut cuts = Vec::new();
        for _ in 0..u16::from_be_bytes(take(&mut r)?) {
            let [kind, flags] = take(&mut r)?;
            cuts.push(Cut {
                kind: match kind {
                    0 => Kind::Sensor,
                    1 => Kind::Preview,
                    2 => Kind::Gone,
                    _ => return err("the sealed original metadata has an unknown part"),
                },
                adobe_rgb: flags & 1 != 0,
                at: usize::try_from(u64::from_be_bytes(take(&mut r)?))?,
                len: usize::try_from(u64::from_be_bytes(take(&mut r)?))?,
                width: u32::from_be_bytes(take(&mut r)?),
                height: u32::from_be_bytes(take(&mut r)?),
            });
        }
        check(&cuts, file_len)?;
        let kept_len = u64::from_be_bytes(take(&mut r)?);
        let cut: usize = cuts.iter().map(|c| c.len).sum();
        if file_len as u64 > u32::MAX as u64 || kept_len != (file_len - cut) as u64 {
            return err("the sealed original metadata has a wrong length");
        }
        let mut kept = Vec::new();
        let mut z = flate2::bufread::ZlibDecoder::new(r).take(kept_len + 1);
        z.read_to_end(&mut kept)?;
        let mut r = z.into_inner().into_inner();
        if kept.len() as u64 != kept_len {
            return err("the sealed original metadata has a wrong length");
        }
        let mut fixed = Vec::new();
        if !r.is_empty() {
            for _ in 0..u16::from_be_bytes(take(&mut r)?) {
                fixed.push((u16::from_be_bytes(take(&mut r)?), take(&mut r)?));
            }
        }
        Ok(Some(Self {
            file_name: String::from_utf8(name.to_vec())?,
            file_len,
            file_sha256,
            samples_sha256,
            compressed_sha256,
            cuts,
            kept,
            fixed,
        }))
    }
}

fn take<const N: usize>(r: &mut &[u8]) -> Result<[u8; N]> {
    match r.split_first_chunk::<N>() {
        Some((a, rest)) => {
            *r = rest;
            Ok(*a)
        }
        None => err("the sealed original metadata is cut short"),
    }
}

fn check(cuts: &[Cut], file_len: usize) -> Result<()> {
    let mut at = 0;
    for c in cuts {
        let end = c.at.checked_add(c.len);
        match end {
            Some(end) if c.at >= at && end <= file_len => at = end,
            _ => return err("parts of the original overlap or lie outside the file"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Vec<u8>, Sealed) {
        let file: Vec<u8> = (0..1000u32).map(|v| (v * 7) as u8).collect();
        let cut = |kind, at, len| Cut {
            kind,
            adobe_rgb: kind == Kind::Preview,
            at,
            len,
            width: 9,
            height: 8,
        };
        let cuts = vec![cut(Kind::Sensor, 500, 300), cut(Kind::Preview, 20, 100)];
        let mut s = Sealed::new(&file, "ä.NEF", [7; 32], cuts).unwrap();
        s.fixed = vec![(256, [3; 32]), (50717, [0; 32])];
        (file, s)
    }

    #[test]
    fn keeps_everything_but_the_cuts() {
        let (file, s) = sample();
        let back = Sealed::from_bytes(&s.to_bytes().unwrap()).unwrap().unwrap();
        assert_eq!(back, s);
        let lossy = Sealed {
            compressed_sha256: Some([9; 32]),
            ..sample().1
        };
        let again = Sealed::from_bytes(&lossy.to_bytes().unwrap()).unwrap();
        assert_eq!(again.unwrap(), lossy);
        let frame = back.frame();
        for (i, (a, b)) in file.iter().zip(&frame).enumerate() {
            let cut = (20..120).contains(&i) || (500..800).contains(&i);
            assert_eq!(*b, if cut { 0 } else { *a });
        }
        assert_eq!(frame.len(), 1000);
    }

    #[test]
    fn notices_every_changed_byte() {
        let (_, s) = sample();
        let good = s.to_bytes().unwrap();
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 1;
            assert!(!matches!(Sealed::from_bytes(&bad), Ok(Some(_))), "byte {i}");
        }
        assert!(Sealed::from_bytes(b"SAMSUNG\0").unwrap().is_none());
        assert!(Sealed::from_bytes(&good[..good.len() - 5]).is_err());
        assert!(Sealed::from_bytes(&[&good[..], b"\0"].concat()).is_ok());
    }

    #[test]
    fn refuses_overlapping_parts() {
        let (file, s) = sample();
        let mut cuts = s.cuts.clone();
        cuts[1].at = 100;
        assert!(Sealed::new(&file, "", [0; 32], cuts.clone()).is_err());
        cuts[1].at = 900;
        assert!(Sealed::new(&file, "", [0; 32], cuts).is_err());
    }
}
