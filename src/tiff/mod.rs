//! Tag lists of TIFF based files: the reader (classic TIFF, both byte orders) and the writer.

pub mod tags;
pub mod writer;

use std::ops::Range;

use crate::{Result, err};

#[derive(Clone, Copy)]
pub struct Tiff<'a> {
    /// Data that offsets are relative to
    pub data: &'a [u8],
    pub le: bool,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub tag: u16,
    pub kind: u16,
    pub count: usize,
    /// Offset of the value in `Tiff::data`
    pub offset: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Ifd {
    pub entries: Vec<Entry>,
    /// Position of the next list in the chain, 0 if this is the last
    pub next: usize,
}

impl<'a> Tiff<'a> {
    /// Parse the header, returns the reader and the offset of the first directory
    pub fn new(data: &'a [u8]) -> Result<(Self, usize)> {
        let le = match data.get(..4) {
            Some(b"II\x2a\0") => true,
            Some(b"MM\0\x2a") => false,
            _ => return err("not a TIFF based file"),
        };
        let tiff = Self { data, le };
        let first = tiff.u32(4)? as usize;
        Ok((tiff, first))
    }

    pub fn bytes(&self, offset: usize, len: usize) -> Result<&'a [u8]> {
        offset
            .checked_add(len)
            .and_then(|end| self.data.get(offset..end))
            .ok_or_else(|| format!("file is cut short: {len} bytes at {offset} are missing").into())
    }

    pub fn u16(&self, offset: usize) -> Result<u16> {
        let b = self.bytes(offset, 2)?.try_into().unwrap();
        Ok(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }

    pub fn u32(&self, offset: usize) -> Result<u32> {
        let b = self.bytes(offset, 4)?.try_into().unwrap();
        Ok(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    pub fn ifd(&self, offset: usize) -> Result<Ifd> {
        let n = self.u16(offset)? as usize;
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let at = offset + 2 + 12 * i;
            let (tag, kind, count) = (self.u16(at)?, self.u16(at + 2)?, self.u32(at + 4)? as usize);
            let size = count.saturating_mul(type_size(kind));
            let offset = if size <= 4 {
                at + 8
            } else {
                self.u32(at + 8)? as usize
            };
            entries.push(Entry {
                tag,
                kind,
                count,
                offset,
            });
        }
        // Lists inside a MakerNote may end without it
        let next = self.u32(offset + 2 + 12 * n).unwrap_or(0) as usize;
        Ok(Ifd { entries, next })
    }

    /// The list at `first` and all that follow it. Some phones end the chain with a position
    /// outside the file instead of 0.
    pub fn chain(&self, first: usize) -> Result<Vec<Ifd>> {
        let (mut lists, mut seen, mut at) = (Vec::new(), Vec::new(), first);
        while at != 0 && (at < self.data.len() || lists.is_empty()) {
            if seen.contains(&at) {
                return err("the chain of tag lists has no end");
            }
            seen.push(at);
            let ifd = self.ifd(at)?;
            at = ifd.next;
            lists.push(ifd);
        }
        Ok(lists)
    }

    /// The lists a tag points to; 0 means none
    pub fn dirs(&self, ifd: &Ifd, tag: u16) -> Result<Vec<Ifd>> {
        let at = self.ints(ifd, tag)?.unwrap_or_default();
        let at = at.iter().filter(|at| **at != 0);
        at.map(|at| self.ifd(*at as usize)).collect()
    }

    /// Positions and lengths of data blocks, from the tags for both
    pub fn blocks(&self, ifd: &Ifd, at: u16, len: u16) -> Result<Vec<Range<usize>>> {
        let at = self.ints(ifd, at)?.unwrap_or_default();
        let len = self.ints(ifd, len)?.unwrap_or_default();
        if at.len() != len.len() {
            return err("data blocks and their lengths don't match");
        }
        let range = |(a, l): (u32, u32)| a as usize..(a as usize).saturating_add(l as usize);
        Ok(at.into_iter().zip(len).map(range).collect())
    }

    pub fn value_bytes(&self, e: &Entry) -> Result<&'a [u8]> {
        self.bytes(e.offset, e.count.saturating_mul(type_size(e.kind)))
    }

    /// Integer values of a tag, `None` if the tag is absent
    pub fn ints(&self, ifd: &Ifd, tag: u16) -> Result<Option<Vec<u32>>> {
        let Some(e) = ifd.get(tag) else {
            return Ok(None);
        };
        let raw = self.value_bytes(e)?;
        Ok(Some(match e.kind {
            1 | 6 | 7 => raw.iter().map(|b| *b as u32).collect(),
            3 => (0..e.count)
                .map(|i| self.u16(e.offset + 2 * i).map(u32::from))
                .collect::<Result<_>>()?,
            4 | 13 => (0..e.count)
                .map(|i| self.u32(e.offset + 4 * i))
                .collect::<Result<_>>()?,
            k => return err(format!("tag {tag} has the unexpected type {k}")),
        }))
    }

    pub fn int(&self, ifd: &Ifd, tag: u16) -> Result<Option<u32>> {
        Ok(self.ints(ifd, tag)?.and_then(|v| v.first().copied()))
    }

    pub fn need(&self, ifd: &Ifd, tag: u16) -> Result<u32> {
        self.int(ifd, tag)?
            .ok_or_else(|| format!("tag {tag} is missing").into())
    }

    /// First value of a FLOAT tag
    pub fn float(&self, ifd: &Ifd, tag: u16) -> Result<Option<f32>> {
        match ifd.get(tag) {
            Some(e) if e.kind == 11 && e.count > 0 => Ok(Some(f32::from_bits(self.u32(e.offset)?))),
            _ => Ok(None),
        }
    }
}

impl Ifd {
    pub fn get(&self, tag: u16) -> Option<&Entry> {
        self.entries.iter().find(|e| e.tag == tag)
    }
}

pub(crate) fn type_size(kind: u16) -> usize {
    match kind {
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => 1,
    }
}
