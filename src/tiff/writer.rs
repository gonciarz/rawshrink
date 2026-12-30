//! Writes TIFF based files: tag lists, their values, then the large data blocks.

use std::collections::BTreeMap;

use crate::{
    Result, err,
    tiff::{Ifd, Tiff, tags::*, type_size},
};

pub enum Value {
    /// TIFF type (1 BYTE, 2 ASCII, 7 UNDEFINED) and the bytes
    Bytes(u16, Vec<u8>),
    Short(Vec<u16>),
    Long(Vec<u32>),
    Rational(Vec<(u32, u32)>),
    Signed(Vec<(i32, i32)>),
    Float(Vec<f32>),
    /// Type, count and bytes copied from a file with the same byte order
    Stored(u16, u32, Vec<u8>),
    /// A MakerNote whose positions count from the start of the file it is from
    Note(Note),
    /// Tag lists this tag points to
    Dirs(Vec<Dir>),
    /// Data this tag points to
    Blocks(Vec<Vec<u8>>),
}

pub struct Note {
    pub bytes: Vec<u8>,
    /// Where it was in that file
    pub from: usize,
    /// Where its tag list begins inside of it
    pub list: usize,
}

impl Note {
    /// `None` if positions in the note don't depend on its place, or that isn't known
    fn new(make: &[u8], bytes: &[u8], from: usize, le: bool) -> Option<Self> {
        let (list, sure) = if bytes.starts_with(b"Panasonic\0") {
            (12, true)
        } else if bytes.starts_with(b"AOC\0") {
            (6, true)
        } else if make.starts_with(b"Canon") {
            (0, true)
        } else if bytes.starts_with(b"LEICA") || bytes.starts_with(b"Ricoh\0") {
            (8, false)
        } else if bytes.starts_with(b"SIGMA\0") {
            (10, false)
        } else {
            return None;
        };
        let note = Self {
            bytes: bytes.to_vec(),
            from,
            list,
        };
        (sure || note.counts_from_file(le)).then_some(note)
    }

    /// Byte order of the list, which may be another than the file's
    fn order(&self, le: bool) -> bool {
        match self.bytes.get(4..6) {
            Some(b"II") if self.list == 6 => return true,
            Some(b"MM") if self.list == 6 => return false,
            _ => {}
        }
        let data = &self.bytes;
        // No list has 256 tags or more; in the wrong order all have
        if (Tiff { data, le }).u16(self.list).is_ok_and(|n| n > 255) {
            !le
        } else {
            le
        }
    }

    /// Where the list has a position instead of a value, and how long the data there is
    fn positions(&self, t: &Tiff) -> Vec<(usize, usize)> {
        (0..t.u16(self.list).map_or(0, usize::from))
            .map_while(|i| {
                let entry = self.list + 2 + 12 * i;
                let len = type_size(t.u16(entry + 2).ok()?)
                    .saturating_mul(t.u32(entry + 4).ok()? as usize);
                Some((entry + 8, len))
            })
            .filter(|(_, len)| *len > 4)
            .collect()
    }

    /// Some models of a brand count from the start of the file, others from that of the note. The data comes after the
    /// list, so the first position tells: counted from the note, it is too low for the other way.
    fn counts_from_file(&self, le: bool) -> bool {
        let t = Tiff {
            data: &self.bytes,
            le: self.order(le),
        };
        let end = self.list + 2 + 12 * t.u16(self.list).map_or(0, usize::from);
        let fits = |start: usize, (slot, len): (usize, usize)| {
            t.u32(slot).is_ok_and(|at| {
                let at = at as usize;
                at >= start + end && at.saturating_add(len) <= start + self.bytes.len()
            })
        };
        let positions = self.positions(&t);
        positions.iter().any(|p| fits(self.from, *p))
            && positions
                .iter()
                .all(|p| fits(self.from, *p) || !fits(0, *p))
    }

    /// The note for another place in a file. `le` is the byte order of the file.
    fn moved(&self, to: u32, le: bool) -> Vec<u8> {
        let le = self.order(le);
        let (mut out, t) = (
            self.bytes.clone(),
            Tiff {
                data: &self.bytes,
                le,
            },
        );
        let within = |at: usize| (self.from..self.from + self.bytes.len()).contains(&at);
        let mut change = |slot: usize| {
            let Ok(old) = t.u32(slot) else { return };
            if within(old as usize) {
                let new = to.wrapping_add(old - self.from as u32);
                let new = if le {
                    new.to_le_bytes()
                } else {
                    new.to_be_bytes()
                };
                out[slot..slot + 4].copy_from_slice(&new);
            }
        };
        for (slot, _) in self.positions(&t) {
            change(slot);
        }
        // Canon writes the note's own position at its end
        let end = self.bytes.len().saturating_sub(8);
        if matches!(
            self.bytes.get(end..end + 4),
            Some(b"II\x2a\0" | b"MM\0\x2a")
        ) {
            change(end + 4);
        }
        out
    }
}

/// The bytes of a color profile, a small file of its own with positions that count from its start
fn profile(t: &Tiff, at: usize) -> Result<Vec<u8>> {
    let data = t.data.get(at..).unwrap_or_default();
    let le = match data.get(..4) {
        Some(b"IIRC") => true,
        Some(b"MMCR") => false,
        _ => return err("not a color profile"),
    };
    let own = Tiff { data, le };
    let first = own.u32(4)? as usize;
    let list = own.ifd(first)?;
    let mut end = first + 2 + 12 * list.entries.len() + 4;
    for e in &list.entries {
        end = end.max(e.offset + own.value_bytes(e)?.len());
    }
    own.bytes(0, end).map(<[u8]>::to_vec)
}

/// One tag list, in ascending order as TIFF wants it
#[derive(Default)]
pub struct Dir(BTreeMap<u16, Value>);

impl Dir {
    pub fn set(&mut self, tag: u16, value: Value) {
        self.0.insert(tag, value);
    }

    /// All tags of another list as well; its values win
    pub fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    /// Data blocks with the tags for their positions and their lengths
    pub fn set_blocks(&mut self, offsets: u16, lengths: u16, blocks: Vec<Vec<u8>>) {
        self.set(
            lengths,
            Value::Long(blocks.iter().map(|b| b.len() as u32).collect()),
        );
        self.set(offsets, Value::Blocks(blocks));
    }

    pub fn get_mut(&mut self, tag: u16) -> Option<&mut Value> {
        self.0.get_mut(&tag)
    }

    /// Type and bytes of a tag as they will be in a file with this byte order
    pub fn stored(&self, tag: u16, le: bool) -> Result<Option<(u16, Vec<u8>)>> {
        let value = self.0.get(&tag).map(|v| encode(v, le)).transpose()?;
        Ok(value.map(|(kind, _, bytes)| (kind, bytes)))
    }

    /// Whole numbers of a tag; `le` is the byte order of values copied from a file
    pub fn ints(&self, tag: u16, le: bool) -> Option<Vec<u32>> {
        match self.0.get(&tag)? {
            Value::Short(v) => Some(v.iter().map(|v| (*v).into()).collect()),
            Value::Long(v) => Some(v.clone()),
            Value::Stored(3, _, bytes) => {
                let read = if le {
                    u16::from_le_bytes
                } else {
                    u16::from_be_bytes
                };
                Some(
                    bytes
                        .as_chunks()
                        .0
                        .iter()
                        .map(|b| read(*b).into())
                        .collect(),
                )
            }
            Value::Stored(4, _, bytes) => {
                let read = if le {
                    u32::from_le_bytes
                } else {
                    u32::from_be_bytes
                };
                Some(bytes.as_chunks().0.iter().map(|b| read(*b)).collect())
            }
            _ => None,
        }
    }

    /// Numbers of a tag that may be fractions
    pub fn numbers(&self, tag: u16, le: bool) -> Option<Vec<f64>> {
        let fraction = |a: f64, b: f64| if b == 0.0 { 0.0 } else { a / b };
        let read = |b: &[u8; 4]| match le {
            true => u32::from_le_bytes(*b),
            false => u32::from_be_bytes(*b),
        };
        match self.0.get(&tag)? {
            Value::Rational(v) => Some(
                v.iter()
                    .map(|(a, b)| fraction((*a).into(), (*b).into()))
                    .collect(),
            ),
            Value::Stored(5, _, bytes) => {
                let numbers: Vec<f64> =
                    bytes.as_chunks().0.iter().map(|b| read(b).into()).collect();
                let pairs = numbers.as_chunks::<2>().0;
                Some(pairs.iter().map(|[a, b]| fraction(*a, *b)).collect())
            }
            _ => {
                let whole = self.ints(tag, le)?;
                Some(whole.into_iter().map(f64::from).collect())
            }
        }
    }

    pub fn remove(&mut self, tag: u16) -> Option<Value> {
        self.0.remove(&tag)
    }

    pub fn tags(&self) -> Vec<u16> {
        self.0.keys().copied().collect()
    }

    /// Everything a tag list of a file holds, with the lists and data it points to.
    /// The result has to be written in the same byte order.
    pub fn load(t: &Tiff, ifd: &Ifd) -> Result<Self> {
        let make = ifd.get(MAKE).map(|e| t.value_bytes(e)).transpose()?;
        Self::load_level(t, ifd, 0, make.unwrap_or_default())
    }

    fn load_level(t: &Tiff, ifd: &Ifd, level: u32, make: &[u8]) -> Result<Self> {
        if level > 4 {
            return err("tag lists are nested too deeply");
        }
        let mut dir = Self::default();
        // Some cameras leave empty entries between the others
        for e in ifd.entries.iter().filter(|e| e.kind != 0) {
            match e.tag {
                SUB_IFDS | EXIF_IFD | GPS_IFD | INTEROP_IFD => {
                    let dirs: Vec<Self> = t
                        .dirs(ifd, e.tag)?
                        .iter()
                        .map(|sub| Self::load_level(t, sub, level + 1, make))
                        .collect::<Result<_>>()?;
                    if !dirs.is_empty() {
                        dir.set(e.tag, Value::Dirs(dirs));
                    }
                }
                STRIP_OFFSETS | TILE_OFFSETS | JPEG_OFFSET => {
                    let lengths = match e.tag {
                        STRIP_OFFSETS => STRIP_BYTE_COUNTS,
                        TILE_OFFSETS => TILE_BYTE_COUNTS,
                        _ => JPEG_LENGTH,
                    };
                    let blocks = t
                        .blocks(ifd, e.tag, lengths)?
                        .into_iter()
                        .map(|b| Ok(t.bytes(b.start, b.len())?.to_vec()))
                        .collect::<Result<_>>()?;
                    dir.set_blocks(e.tag, lengths, blocks);
                }
                STRIP_BYTE_COUNTS | TILE_BYTE_COUNTS | JPEG_LENGTH => {}
                EXTRA_CAMERA_PROFILES => {
                    let at = t.ints(ifd, e.tag)?.unwrap_or_default();
                    let profiles = at.iter().map(|at| profile(t, *at as usize));
                    // One that can't be read is of no use to anybody
                    let profiles: Vec<_> = profiles.filter_map(Result::ok).collect();
                    if !profiles.is_empty() {
                        dir.set(e.tag, Value::Blocks(profiles));
                    }
                }
                MAKER_NOTE
                    if let Some(note) = Note::new(make, t.value_bytes(e)?, e.offset, t.le) =>
                {
                    dir.set(e.tag, Value::Note(note));
                }
                _ => dir.set(
                    e.tag,
                    Value::Stored(e.kind, e.count as u32, t.value_bytes(e)?.to_vec()),
                ),
            }
        }
        Ok(dir)
    }

    pub fn ascii(&mut self, tag: u16, text: &str) {
        self.set(tag, Value::Bytes(2, [text.as_bytes(), b"\0"].concat()));
    }
}

/// The original's metadata as DNG tags, without those for the size and place of its pictures
pub struct DngTags {
    pub main: Dir,
    pub raw: Dir,
    /// Byte order the tags have to be written in
    pub le: bool,
}

pub fn write(root: &Dir, le: bool) -> Result<Vec<u8>> {
    let mut w = Writer {
        out: Vec::new(),
        le,
        blocks: Vec::new(),
    };
    w.out
        .extend_from_slice(if le { b"II\x2a\0" } else { b"MM\0\x2a" });
    w.out.extend(w.u32(8));
    w.dir(root)?;
    for (slot, block) in std::mem::take(&mut w.blocks) {
        let at = w.here()?;
        w.out.extend_from_slice(block);
        w.patch(slot, at);
    }
    w.here()?;
    Ok(w.out)
}

struct Writer<'a> {
    out: Vec<u8>,
    le: bool,
    /// Where the position of a block has to be entered, and the block
    blocks: Vec<(usize, &'a [u8])>,
}

impl<'a> Writer<'a> {
    fn u16(&self, v: u16) -> [u8; 2] {
        u16_bytes(v, self.le)
    }

    fn u32(&self, v: u32) -> [u8; 4] {
        u32_bytes(v, self.le)
    }

    /// Next even position, which has to fit into 32 bits
    fn here(&mut self) -> Result<u32> {
        if self.out.len() % 2 == 1 {
            self.out.push(0);
        }
        u32::try_from(self.out.len()).or_else(|_| err("the file would be larger than 4 GB"))
    }

    fn patch(&mut self, slot: usize, v: u32) {
        let v = self.u32(v);
        self.out[slot..slot + 4].copy_from_slice(&v);
    }

    fn dir(&mut self, dir: &'a Dir) -> Result<u32> {
        let start = self.here()?;
        let count = u16::try_from(dir.0.len()).or_else(|_| err("too many tags"))?;
        self.out.extend(self.u16(count));
        let entries = self.out.len();
        self.out.resize(entries + 12 * dir.0.len() + 4, 0);
        for (i, (tag, value)) in dir.0.iter().enumerate() {
            let (kind, count, bytes) = encode(value, self.le)?;
            let entry = entries + 12 * i;
            let head = [&self.u16(*tag)[..], &self.u16(kind), &self.u32(count)].concat();
            self.out[entry..entry + 8].copy_from_slice(&head);
            let at = if bytes.len() <= 4 {
                self.out[entry + 8..entry + 8 + bytes.len()].copy_from_slice(&bytes);
                entry + 8
            } else {
                let at = self.here()?;
                self.out.extend_from_slice(&bytes);
                self.patch(entry + 8, at);
                at as usize
            };
            match value {
                Value::Note(note) => {
                    let moved = note.moved(at as u32, self.le);
                    self.out[at..at + moved.len()].copy_from_slice(&moved);
                }
                Value::Dirs(dirs) => {
                    for (k, d) in dirs.iter().enumerate() {
                        let child = self.dir(d)?;
                        self.patch(at + 4 * k, child);
                    }
                }
                Value::Blocks(blocks) => {
                    for (k, b) in blocks.iter().enumerate() {
                        self.blocks.push((at + 4 * k, b));
                    }
                }
                _ => {}
            }
        }
        Ok(start)
    }
}

/// Type, count and bytes; positions are zero until they are known
fn encode(value: &Value, le: bool) -> Result<(u16, u32, Vec<u8>)> {
    let (kind, count, bytes) = match value {
        Value::Bytes(kind, b) => (*kind, b.len(), b.clone()),
        Value::Short(v) => (
            3,
            v.len(),
            v.iter().flat_map(|v| u16_bytes(*v, le)).collect(),
        ),
        Value::Long(v) => (
            4,
            v.len(),
            v.iter().flat_map(|v| u32_bytes(*v, le)).collect(),
        ),
        Value::Rational(v) => (
            5,
            v.len(),
            v.iter()
                .flat_map(|(a, b)| [u32_bytes(*a, le), u32_bytes(*b, le)].concat())
                .collect(),
        ),
        Value::Signed(v) => (
            10,
            v.len(),
            v.iter()
                .flat_map(|(a, b)| [u32_bytes(*a as u32, le), u32_bytes(*b as u32, le)].concat())
                .collect(),
        ),
        Value::Float(v) => (
            11,
            v.len(),
            v.iter().flat_map(|v| u32_bytes(v.to_bits(), le)).collect(),
        ),
        Value::Stored(kind, count, b) => (*kind, *count as usize, b.clone()),
        Value::Note(n) => (7, n.bytes.len(), n.bytes.clone()),
        Value::Dirs(v) => (4, v.len(), vec![0; 4 * v.len()]),
        Value::Blocks(v) => (4, v.len(), vec![0; 4 * v.len()]),
    };
    match u32::try_from(count) {
        Ok(count) => Ok((kind, count, bytes)),
        Err(_) => err("a tag is too long"),
    }
}

fn u16_bytes(v: u16, le: bool) -> [u8; 2] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}

fn u32_bytes(v: u32, le: bool) -> [u8; 4] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_note_points_to_its_values() {
        for le in [true, false] {
            let mut note = Dir::default();
            note.set(1, Value::Long(vec![7, 8, 9]));
            note.set(2, Value::Short(vec![5]));
            let mut file = write(&note, le).unwrap();
            let end = if le {
                *b"II\x2a\0\x08\0\0\0"
            } else {
                *b"MM\0\x2a\0\0\0\x08"
            };
            file.extend(end);
            let mut exif = Dir::default();
            exif.set(
                MAKER_NOTE,
                Value::Note(Note {
                    bytes: file[8..].to_vec(),
                    from: 8,
                    list: 0,
                }),
            );
            let mut root = Dir::default();
            root.ascii(MAKE, "Canon");
            root.set(EXIF_IFD, Value::Dirs(vec![exif]));
            // Moved twice, the second time with something longer in front
            let first = write(&root, le).unwrap();
            let (t, at) = Tiff::new(&first).unwrap();
            let mut again = Dir::load(&t, &t.ifd(at).unwrap()).unwrap();
            again.ascii(270, "a longer text");
            for file in [first, write(&again, le).unwrap()] {
                let (t, at) = Tiff::new(&file).unwrap();
                let exif = t.dirs(&t.ifd(at).unwrap(), EXIF_IFD).unwrap().remove(0);
                let entry = exif.get(MAKER_NOTE).unwrap();
                let note = t.ifd(entry.offset).unwrap();
                assert_eq!(t.ints(&note, 1).unwrap().unwrap(), [7, 8, 9]);
                assert_eq!(t.int(&note, 2).unwrap(), Some(5));
                let end = entry.offset + entry.count - 4;
                assert_eq!(t.u32(end).unwrap() as usize, entry.offset);
            }
        }
    }

    /// Leica: one tag with data after the list, whose position counts from `base`
    fn leica(base: usize, le: bool) -> Vec<u8> {
        let short = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let long = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut note = b"LEICA\0\x08\0".to_vec();
        for v in [1, 0x500, 7] {
            note.extend(short(v));
        }
        note.extend(long(6));
        note.extend(long(base as u32 + 26));
        note.extend([0; 4]);
        note.extend(b"lens 1");
        note
    }

    #[test]
    fn positions_of_a_note_tell_where_they_count_from() {
        for (file, own) in [(true, true), (true, false), (false, false), (false, true)] {
            let note = Note::new(b"LEICA", &leica(1000, own), 1000, file).unwrap();
            assert_eq!(note.moved(70000, file), leica(70000, own));
            // Counted from the note: nothing to do
            assert!(Note::new(b"LEICA", &leica(0, own), 1000, file).is_none());
        }
        assert!(Note::new(b"LEICA", b"LEICA\0\x08\0", 1000, true).is_none());
    }

    #[test]
    fn reads_back_in_both_byte_orders() {
        for le in [true, false] {
            let mut child = Dir::default();
            child.set(256, Value::Long(vec![70000]));
            child.set_blocks(273, 279, vec![vec![1, 2, 3], vec![4; 9]]);
            let mut root = Dir::default();
            root.set(330, Value::Dirs(vec![child, Dir::default()]));
            root.ascii(271, "NIKON");
            root.set(258, Value::Short(vec![8, 9, 10]));
            root.set(277, Value::Short(vec![3]));
            root.set(52553, Value::Float(vec![0.5]));
            let file = write(&root, le).unwrap();
            let (t, first) = Tiff::new(&file).unwrap();
            let d = t.ifd(first).unwrap();
            assert_eq!(t.ints(&d, 258).unwrap().unwrap(), [8, 9, 10]);
            assert_eq!(t.need(&d, 277).unwrap(), 3);
            assert_eq!(t.float(&d, 52553).unwrap(), Some(0.5));
            assert_eq!(t.value_bytes(d.get(271).unwrap()).unwrap(), b"NIKON\0");
            let subs = t.ints(&d, 330).unwrap().unwrap();
            let c = t.ifd(subs[0] as usize).unwrap();
            assert_eq!(t.need(&c, 256).unwrap(), 70000);
            let at = t.ints(&c, 273).unwrap().unwrap();
            let len = t.ints(&c, 279).unwrap().unwrap();
            assert_eq!(len, [3, 9]);
            assert_eq!(t.bytes(at[0] as usize, 3).unwrap(), [1, 2, 3]);
            assert_eq!(t.bytes(at[1] as usize, 9).unwrap(), [4; 9]);
            assert!(t.ifd(subs[1] as usize).unwrap().entries.is_empty());
        }
    }
}
