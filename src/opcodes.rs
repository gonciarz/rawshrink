//! OpcodeList1: corrections that programs apply to the values as they are in the file, before the linearization table.
//! In a lossy file these are other values, so what depends on them has to be done before.

use crate::{
    Result, err,
    raw::Raw,
    tiff::{
        Tiff,
        tags::*,
        writer::{DngTags, Value},
    },
};

const FIX_BAD_PIXELS_CONSTANT: u32 = 4;
const FIX_BAD_PIXELS_LIST: u32 = 5;

/// Take the corrections that need the stored values out of the tags. Gives the values that mark dead pixels,
/// for [`fill`]. Lists of places stay, all others are refused.
pub fn take_marks(tags: &mut DngTags) -> Result<Vec<u32>> {
    let Some((_, list)) = tags.raw.stored(OPCODE_LIST_1, tags.le)? else {
        return Ok(Vec::new());
    };
    // Always in this byte order
    let t = Tiff {
        data: &list,
        le: false,
    };
    let (mut marks, mut kept, mut count) = (Vec::new(), Vec::new(), 0u32);
    let mut at = 4usize;
    for _ in 0..t.u32(0)? {
        let len = (t.u32(at + 12)? as usize).saturating_add(16);
        let opcode = t.bytes(at, len)?;
        match t.u32(at)? {
            FIX_BAD_PIXELS_CONSTANT => marks.push(t.u32(at + 16)?),
            FIX_BAD_PIXELS_LIST => {
                kept.extend_from_slice(opcode);
                count += 1;
            }
            _ => {
                return err(
                    "the file asks programs to correct the stored values (OpcodeList1), which a loss would spoil; use lossless",
                );
            }
        }
        at += len;
    }
    if count == 0 {
        tags.raw.remove(OPCODE_LIST_1);
    } else if !marks.is_empty() {
        let list = [&count.to_be_bytes()[..], &kept].concat();
        tags.raw.set(OPCODE_LIST_1, Value::Bytes(7, list));
    }
    Ok(marks)
}

/// Give each pixel with the value `mark` the average of its nearest neighbours of the same color, as programs do that
/// read the original. One whose neighbours are all marked stays. `origin`: row and column where the mosaic begins.
///
/// The opcode has its own number for the mosaic, but files count it in two different ways, so the mosaic of the file is used.
pub fn fill(raw: &mut Raw, mark: u32, origin: (usize, usize)) -> Result<()> {
    const GREEN: u32 = 1;
    let green_on_even = match raw.cfa[..] {
        [2, 2, GREEN, b, c, GREEN] if b != GREEN && c != GREEN => true,
        [2, 2, a, GREEN, GREEN, d] if a != GREEN && d != GREEN => false,
        _ => {
            return err(
                "dead pixels are marked in a kind of mosaic that is not supported; use lossless",
            );
        }
    };
    let (w, h) = (raw.width, raw.height);
    let old = &raw.samples;
    let is_marked = |v: u16| u32::from(v) == mark;
    let mut new = Vec::new();
    for at in (0..old.len()).filter(|i| is_marked(old[*i])) {
        let (x, y) = (at % w, at / w);
        let even = (x + y + origin.0 + origin.1).is_multiple_of(2);
        let near = if even == green_on_even {
            [(-1, -1), (1, -1), (-1, 1), (1, 1)]
        } else {
            [(0, -2), (-2, 0), (2, 0), (0, 2)]
        };
        let (mut sum, mut n) = (0, 0);
        for (dx, dy) in near {
            if let (Some(x), Some(y)) = (x.checked_add_signed(dx), y.checked_add_signed(dy))
                && x < w
                && y < h
                && !is_marked(old[y * w + x])
            {
                sum += u32::from(old[y * w + x]);
                n += 1;
            }
        }
        if let Some(mean) = (sum + n / 2).checked_div(n) {
            new.push((at, mean as u16));
        }
    }
    for (at, value) in new {
        raw.samples[at] = value;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red 100, green 200, blue 300, with `cfa` for the pixel at 0, 0
    fn mosaic(cfa: [u32; 4]) -> Raw {
        let (width, height) = (8, 6);
        let color = |i: usize| cfa[i / width % 2 * 2 + i % width % 2];
        Raw {
            width,
            height,
            channels: 1,
            samples: (0..width * height)
                .map(|i| 100 + 100 * color(i) as u16)
                .collect(),
            cfa: [vec![2, 2], cfa.to_vec()].concat(),
            ..Raw::default()
        }
    }

    #[test]
    fn dead_pixels_get_the_color_of_their_place() {
        for cfa in [[0, 1, 1, 2], [1, 0, 2, 1], [1, 2, 0, 1], [2, 1, 1, 0]] {
            let good = mosaic(cfa).samples;
            // Corners, borders and both colors next to each other
            let mut raw = mosaic(cfa);
            for at in [0, 7, 18, 19, 40, 47] {
                raw.samples[at] = 0;
            }
            fill(&mut raw, 0, (0, 0)).unwrap();
            assert_eq!(raw.samples, good, "{cfa:?}");
            fill(&mut raw, 5, (0, 0)).unwrap();
            assert_eq!(raw.samples, good);
        }
        // The mosaic of the file begins one column later
        let mut raw = mosaic([0, 1, 1, 2]);
        let good = raw.samples.clone();
        raw.cfa = vec![2, 2, 1, 0, 2, 1];
        raw.samples[18] = 0;
        raw.samples[19] = 0;
        fill(&mut raw, 0, (0, 1)).unwrap();
        assert_eq!(raw.samples, good);
    }

    #[test]
    fn only_neighbours_with_a_value_count() {
        let mut raw = mosaic([0, 1, 1, 2]);
        // Red at row 2, column 2, and three of its neighbours
        for at in [18, 2, 16, 20] {
            raw.samples[at] = 0;
        }
        raw.samples[34] = 150;
        fill(&mut raw, 0, (0, 0)).unwrap();
        assert_eq!(raw.samples[18], 150);
        // Nothing to go by
        raw.samples.fill(0);
        fill(&mut raw, 0, (0, 0)).unwrap();
        assert!(raw.samples.iter().all(|s| *s == 0));
        raw.cfa.clear();
        assert!(fill(&mut raw, 0, (0, 0)).is_err());
    }
}
