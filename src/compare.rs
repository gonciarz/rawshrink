//! Compares the sensor data of two files.

use crate::raw::Raw;

#[derive(Debug, Default, PartialEq)]
pub struct Difference {
    pub same_shape: bool,
    /// Number of samples that differ
    pub differing: usize,
    pub min: i32,
    pub max: i32,
    pub rms: f64,
    /// Row, column, channel, value in A, value in B
    pub first: Option<(usize, usize, usize, u16, u16)>,
    pub same_cfa: bool,
    pub same_linearization: bool,
}

impl Difference {
    pub fn identical(&self) -> bool {
        self.same_shape && self.differing == 0 && self.same_cfa && self.same_linearization
    }
}

/// Two files next to each other, as they were compared
pub struct Comparison {
    pub a: Raw,
    pub b: Raw,
    /// One of them is lossy and has its own linearization table and white level, so the samples of both were
    /// compared after these
    pub linear: bool,
    pub difference: Difference,
}

/// Compare two files, lossy ones too
pub fn files(mut a: Raw, mut b: Raw) -> Comparison {
    let linear = a.lossy || b.lossy;
    if linear {
        (a, b) = (a.into_linear(), b.into_linear());
        if b.lossy {
            b = b.with_white(&a.white);
        } else {
            a = a.with_white(&b.white);
        }
    }
    let difference = compare(&a, &b);
    Comparison {
        a,
        b,
        linear,
        difference,
    }
}

/// Compares every stored sample directly, checksums play no part
pub(crate) fn compare(a: &Raw, b: &Raw) -> Difference {
    let mut d = Difference {
        same_shape: (a.width, a.height, a.channels) == (b.width, b.height, b.channels)
            && a.samples.len() == b.samples.len(),
        same_cfa: a.cfa == b.cfa,
        same_linearization: a.linearization == b.linearization,
        ..Default::default()
    };
    if !d.same_shape {
        return d;
    }
    let mut squares = 0f64;
    for (i, (x, y)) in a.samples.iter().zip(&b.samples).enumerate() {
        if x != y {
            let diff = *y as i32 - *x as i32;
            d.first.get_or_insert((
                i / (a.width * a.channels),
                i / a.channels % a.width,
                i % a.channels,
                *x,
                *y,
            ));
            d.differing += 1;
            d.min = d.min.min(diff);
            d.max = d.max.max(diff);
            squares += (diff as f64).powi(2);
        }
    }
    d.rms = (squares / a.samples.len() as f64).sqrt();
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(samples: Vec<u16>) -> Raw {
        Raw {
            width: 4,
            height: 2,
            channels: 1,
            samples,
            ..Raw::default()
        }
    }

    #[test]
    fn finds_one_changed_bit() {
        let a = raw((100..108).collect());
        let mut b = raw((100..108).collect());
        assert!(compare(&a, &b).identical());
        assert_eq!(a.sha256(), b.sha256());
        b.samples[6] ^= 1;
        let d = compare(&a, &b);
        assert!(!d.identical());
        assert_eq!((d.differing, d.first), (1, Some((1, 2, 0, 106, 107))));
        assert_ne!(a.sha256(), b.sha256());
    }

    #[test]
    fn lossy_file_is_compared_on_the_scale_of_the_original() {
        let original = || Raw {
            white: vec![100],
            ..raw((0..8).map(|v| v * 10).collect())
        };
        // Stored values count in tens, and white is twice as high
        let lossy = |samples| Raw {
            linearization: (0..8).map(|v| v * 20).collect(),
            white: vec![200],
            lossy: true,
            ..raw(samples)
        };
        for (a, b) in [
            (original(), lossy((0..8).collect())),
            (lossy((0..8).collect()), original()),
        ] {
            let c = files(a, b);
            assert!(c.linear && c.difference.differing == 0);
        }
        let c = files(original(), lossy(vec![0, 1, 2, 3, 4, 5, 6, 6]));
        assert_eq!((c.difference.differing, c.difference.min), (1, -10));
        // Without a lossy file the stored values count, also with different tables
        let mut other = original();
        other.linearization = vec![0, 2];
        let c = files(original(), other);
        assert!(!c.linear && !c.difference.identical() && c.difference.differing == 0);
    }

    #[test]
    fn finds_a_changed_table() {
        let (a, mut b) = (raw(vec![0; 8]), raw(vec![0; 8]));
        b.linearization = vec![0, 2];
        assert!(!compare(&a, &b).identical());
    }
}
