//! Lossless JPEG (ITU-T T.81, process 14) decoder, and an encoder that reuses
//! the header of an existing stream to prove that decoding lost nothing.

use rayon::prelude::*;

use crate::{Result, err, layout::Block, raw::Proof};

struct Component {
    codes: [Option<(u16, u8)>; 17],
    /// (code length, category) by the next 16 bits, length 0 is invalid
    lookup: Vec<(u8, u8)>,
}

struct Header {
    precision: u32,
    width: usize,
    height: usize,
    /// Colors with fewer samples than others, as in Canon's small raws
    subsampled: bool,
    comps: Vec<Component>,
    predictor: u8,
    /// Rows between restart markers
    restart_rows: usize,
    scan: usize,
}

fn u16be(d: &[u8], at: usize) -> Result<usize> {
    match d.get(at..at + 2) {
        Some(b) => Ok((b[0] as usize) << 8 | b[1] as usize),
        None => err("lossless JPEG header is cut short"),
    }
}

fn component(counts: &[u8], symbols: &[u8]) -> Result<Component> {
    let mut codes = [None; 17];
    let mut lookup = vec![(0, 0); 1 << 16];
    let (mut code, mut next) = (0usize, 0);
    for len in 1..=16usize {
        for _ in 0..counts[len - 1] {
            let sym = symbols[next];
            next += 1;
            if sym > 16 || code >= 1 << len {
                return err("lossless JPEG has an invalid Huffman table");
            }
            codes[sym as usize] = Some((code as u16, len as u8));
            let first = code << (16 - len);
            lookup[first..first + (1 << (16 - len))].fill((len as u8, sym));
            code += 1;
        }
        code <<= 1;
    }
    Ok(Component { codes, lookup })
}

fn header(d: &[u8]) -> Result<Header> {
    if d.get(..2) != Some(&[0xff, 0xd8]) {
        return err("not a JPEG stream");
    }
    let mut tables: [Option<(Vec<u8>, Vec<u8>)>; 4] = Default::default();
    let mut frame = None;
    let mut subsampled = false;
    let mut restart = 0;
    let mut at = 2;
    loop {
        let (marker, len) = (u16be(d, at)?, u16be(d, at + 2)?);
        let Some(seg) = d.get(at + 4..at + 2 + len.max(2)) else {
            return err("lossless JPEG header is cut short");
        };
        at += 2 + len;
        match marker {
            0xffc3 if seg.len() >= 6 => {
                subsampled = seg[6..]
                    .chunks(3)
                    .any(|c| c.get(1).is_some_and(|s| *s != 0x11));
                frame = Some((
                    seg[0] as u32,
                    u16be(seg, 1)?,
                    u16be(seg, 3)?,
                    seg[5] as usize,
                ))
            }
            0xffc0..=0xffc2 | 0xffc5..=0xffcf => {
                return err("JPEG stream is not lossless Huffman coded");
            }
            0xffdd => restart = u16be(seg, 0)?,
            0xffc4 => {
                let mut s = seg;
                while s.len() >= 17 {
                    let n: usize = s[1..17].iter().map(|c| *c as usize).sum();
                    let (Some(symbols), id) = (s.get(17..17 + n), (s[0] & 15) as usize) else {
                        return err("lossless JPEG has a cut Huffman table");
                    };
                    if id > 3 {
                        return err("lossless JPEG has an invalid Huffman table");
                    }
                    tables[id] = Some((s[1..17].to_vec(), symbols.to_vec()));
                    s = &s[17 + n..];
                }
            }
            0xffda => {
                let Some((precision, height, width, nc)) = frame else {
                    return err("lossless JPEG has no frame header");
                };
                if seg.len() != 4 + 2 * nc
                    || seg[0] as usize != nc
                    || nc == 0
                    || width == 0
                    || height == 0
                {
                    return err("lossless JPEG layout is not supported");
                }
                let predictor = seg[1 + 2 * nc];
                if !(1..=7).contains(&predictor)
                    || seg[3 + 2 * nc] != 0
                    || !(2..=16).contains(&precision)
                {
                    return err("lossless JPEG parameters are not supported");
                }
                if restart % width != 0 {
                    return err("lossless JPEG with restarts inside rows is not supported");
                }
                let comps = (0..nc)
                    .map(|c| match tables.get((seg[2 + 2 * c] >> 4) as usize) {
                        Some(Some((counts, symbols))) => component(counts, symbols),
                        _ => err("lossless JPEG lacks a Huffman table"),
                    })
                    .collect::<Result<_>>()?;
                let restart_rows = if restart == 0 {
                    height
                } else {
                    restart / width
                };
                return Ok(Header {
                    precision,
                    width,
                    height,
                    subsampled,
                    comps,
                    predictor,
                    restart_rows,
                    scan: at,
                });
            }
            _ => {}
        }
    }
}

/// What the header says: samples per row, rows, components and bits. `None` for other data.
pub struct Info {
    pub row: usize,
    pub height: usize,
    pub components: usize,
    pub bits: u32,
    pub subsampled: bool,
}

pub fn info(d: &[u8]) -> Option<Info> {
    let h = header(d).ok()?;
    Some(Info {
        row: h.width * h.comps.len(),
        height: h.height,
        components: h.comps.len(),
        bits: h.precision,
        subsampled: h.subsampled,
    })
}

/// Split the scan at its restart markers. Returns the coded bytes of each part.
fn parts(d: &[u8]) -> Result<Vec<&[u8]>> {
    let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
    while i + 1 < d.len() {
        if d[i] != 0xff || d[i + 1] == 0 {
            i += 1;
            continue;
        }
        out.push(&d[start..i]);
        match d[i + 1] {
            m @ 0xd0..=0xd7 if (m - 0xd0) as usize == (out.len() - 1) % 8 => {
                i += 2;
                start = i;
            }
            0xd9 => return Ok(out),
            m => return err(format!("lossless JPEG has the unexpected marker {m:02x}")),
        }
    }
    err("lossless JPEG has no end marker")
}

#[inline]
fn predict(h: &Header, done: &[u16], row: usize, i: usize) -> u16 {
    let nc = h.comps.len();
    let x = i % row;
    if i < row {
        return if x < nc {
            1 << (h.precision - 1)
        } else {
            done[i - nc]
        };
    }
    if x < nc {
        return done[i - row];
    }
    let (a, b, c) = (
        done[i - nc] as i32,
        done[i - row] as i32,
        done[i - row - nc] as i32,
    );
    (match h.predictor {
        1 => a,
        2 => b,
        3 => c,
        4 => a + b - c,
        5 => a + ((b - c) >> 1),
        6 => b + ((a - c) >> 1),
        _ => (a + b) >> 1,
    }) as u16
}

fn decode_part(h: &Header, coded: &[u8], out: &mut [u16]) -> Result<()> {
    let row = h.width * h.comps.len();
    let (mut buf, mut have, mut pos, mut fake) = (0u64, 0u32, 0usize, 0u32);
    for i in 0..out.len() {
        while have <= 48 {
            let byte = match coded.get(pos) {
                Some(b) => {
                    pos += if *b == 0xff { 2 } else { 1 };
                    *b
                }
                None => {
                    fake += 8;
                    0
                }
            };
            buf |= (byte as u64) << (56 - have);
            have += 8;
        }
        let (len, cat) = h.comps[i % h.comps.len()].lookup[(buf >> 48) as usize];
        if len == 0 {
            return err("lossless JPEG data is damaged");
        }
        buf <<= len;
        have -= len as u32;
        let diff = match cat {
            0 => 0,
            16 => 32768,
            _ => {
                let v = (buf >> (64 - cat as u32)) as i32;
                buf <<= cat;
                have -= cat as u32;
                if v < 1 << (cat - 1) {
                    v - (1 << cat) + 1
                } else {
                    v
                }
            }
        };
        // Never accept samples made of bits that are not in the file
        if have < fake {
            return err("lossless JPEG data is cut short");
        }
        out[i] = predict(h, out, row, i).wrapping_add(diff as u16);
    }
    Ok(())
}

fn encode_part(h: &Header, samples: &[u16]) -> Option<Vec<u8>> {
    let row = h.width * h.comps.len();
    let mut out = Vec::with_capacity(samples.len() * 2);
    let (mut acc, mut n) = (0u64, 0u32);
    let mut put = |v: u32, bits: u32, out: &mut Vec<u8>| {
        acc = acc << bits | v as u64;
        n += bits;
        while n >= 8 {
            n -= 8;
            let b = (acc >> n) as u8;
            out.push(b);
            if b == 0xff {
                out.push(0);
            }
        }
        n
    };
    let mut pending = 0;
    for i in 0..samples.len() {
        let diff = samples[i].wrapping_sub(predict(h, samples, row, i)) as i16 as i32;
        let cat = 32 - diff.unsigned_abs().leading_zeros();
        let (code, len) = h.comps[i % h.comps.len()].codes[cat as usize]?;
        pending = put(code as u32, len as u32, &mut out);
        if (1..16).contains(&cat) {
            let v = if diff < 0 { diff - 1 } else { diff } as u32 & ((1 << cat) - 1);
            pending = put(v, cat, &mut out);
        }
    }
    if pending > 0 {
        put((1 << (8 - pending)) - 1, 8 - pending, &mut out);
    }
    Some(out)
}

/// The coded samples between headers and end marker, made with the headers of `d`
pub fn encode(d: &[u8], samples: &[u16]) -> Result<Vec<u8>> {
    let h = header(d)?;
    if samples.len() != h.width * h.comps.len() * h.height {
        return err("sensor data does not match the lossless JPEG header");
    }
    let parts = samples
        .par_chunks(h.width * h.comps.len() * h.restart_rows)
        .map(|s| encode_part(&h, s))
        .collect::<Option<Vec<_>>>();
    let Some(parts) = parts else {
        return err("the original Huffman tables can't store this sensor data");
    };
    let mut out = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.extend([0xff, 0xd0 + ((i - 1) % 8) as u8]);
        }
        out.extend(part);
    }
    Ok(out)
}

/// Decode a stream. With `prove` the samples are encoded again with the
/// tables of the stream and compared with its bytes.
pub fn decode(d: &[u8], prove: bool) -> Result<Block> {
    let h = header(d)?;
    let row = h.width * h.comps.len();
    let parts = parts(&d[h.scan..])?;
    if parts.len() != h.height.div_ceil(h.restart_rows) {
        return err("lossless JPEG has the wrong number of restart parts");
    }
    let mut samples = vec![0u16; row * h.height];
    let proven = samples
        .par_chunks_mut(row * h.restart_rows)
        .zip(&parts)
        .map(|(out, coded)| {
            decode_part(&h, coded, out)?;
            Ok(prove && encode_part(&h, out).is_some_and(|again| again == *coded))
        })
        .collect::<Result<Vec<bool>>>()?;
    let coded: usize = parts.iter().map(|p| p.len()).sum();
    Ok(Block {
        proof: Proof::of(prove, proven.iter().all(|p| *p)),
        coded: h.scan..h.scan + coded + 2 * (parts.len() - 1),
        ..Block::new(row, h.height, samples)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Stream with every category coded in 5 bits, for `nc` components
    pub(crate) fn stream(
        nc: usize,
        w: usize,
        h: usize,
        pred: u8,
        restart_rows: usize,
        samples: &[u16],
    ) -> Vec<u8> {
        let mut d = vec![
            0xff,
            0xd8,
            0xff,
            0xc3,
            0,
            (8 + 3 * nc) as u8,
            16,
            0,
            h as u8,
            0,
            w as u8,
            nc as u8,
        ];
        (0..nc).for_each(|c| d.extend([c as u8, 0x11, 0]));
        d.extend([
            0xff,
            0xc4,
            0,
            19 + 17,
            0,
            0,
            0,
            0,
            0,
            17,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
        d.extend(0..17u8);
        d.extend([0xff, 0xdd, 0, 4, 0, (restart_rows * w) as u8]);
        d.extend([0xff, 0xda, 0, (6 + 2 * nc) as u8, nc as u8]);
        (0..nc).for_each(|c| d.extend([c as u8, 0]));
        d.extend([pred, 0, 0]);
        let head = header(&d).unwrap();
        for (i, part) in samples.chunks(restart_rows * w * nc).enumerate() {
            if i > 0 {
                d.extend([0xff, 0xd0 + ((i - 1) % 8) as u8]);
            }
            d.extend(encode_part(&head, part).unwrap());
        }
        d.extend([0xff, 0xd9]);
        d
    }

    #[test]
    fn round_trip_all_predictors_full_range() {
        for nc in 1..=3 {
            for pred in 1..=7 {
                let mut x = 1u32;
                let samples: Vec<u16> = (0..10 * 9 * nc)
                    .map(|_| {
                        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                        (x >> 16) as u16
                    })
                    .collect();
                let d = decode(&stream(nc, 10, 9, pred, 2, &samples), true).unwrap();
                assert_eq!(d.samples, samples, "nc {nc} predictor {pred}");
                assert_eq!(d.proof, Proof::ReencodedIdentical);
                let s = stream(nc, 10, 9, pred, 2, &samples);
                assert_eq!(encode(&s, &samples).unwrap(), s[d.coded]);
            }
        }
    }

    #[test]
    fn missing_data_is_an_error() {
        let s = stream(1, 10, 4, 1, 4, &[1234; 40]);
        let mut cut = s[..s.len() - 6].to_vec();
        cut.extend([0xff, 0xd9]);
        assert!(decode(&cut, true).is_err());
    }
}
