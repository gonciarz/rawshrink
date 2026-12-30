//! Fujifilm models whose raws can become a DNG, one line for each. Not formatted by rustfmt, which would make five of it.
//!
//! camera(model as the camera writes it, color matrix, &[area(size, (left, top, width, height)), one for each size of photo])
//! What the numbers mean: `Camera` and `Frame` in `camera.rs`, also where they come from. Every model was checked on a photo.

use super::{Camera, area, camera};

#[rustfmt::skip]
pub const CAMERAS: &[Camera] = &[
    camera("GFX 50S", [11756, -4754, -874, -3056, 11045, 2305, -381, 1457, 6006], &[area((9216, 6210), (0, 0, 8280, 6208))]),
    camera("X-T2", [11434, -4948, -1210, -3746, 12042, 1903, -666, 1479, 5235], &[area((6048, 4038), (0, 6, 6032, 4028))]),
    // Matrix calculated from sensitivities that Weta Digital measured (rawtoaces-data).
    // The files say which part of the frame is shown.
    camera("GFX 100", [8350, -2333, -759, -4758, 11895, 2413, -1262, 1948, 5417], &[]),
    camera("GFX100S", [8350, -2333, -759, -4758, 11895, 2413, -1262, 1948, 5417], &[]), // sensor of the GFX 100
    camera("X-T3", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X-T4", [7717, -2157, -707, -4396, 11418, 2535, -1252, 1925, 5424], &[]),
    // Matrix of the X-T3. That they have its sensor (X-Trans CMOS 4) isn't confirmed by a source from Fujifilm yet.
    camera("X-M5", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X-Pro3", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X-S10", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X-T30 II", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X-T30 III", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
    camera("X100V", [7857, -2210, -715, -4566, 11563, 2551, -1243, 1912, 5625], &[]),
];
