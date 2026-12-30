//! Pentax models whose raws can become a DNG, one line for each. Not formatted by rustfmt, which would make five of it.
//!
//! camera(model as the camera writes it, color matrix, &[area(size, (left, top, width, height)), one for each size of photo])
//! What the numbers mean: `Camera` and `Frame` in `camera.rs`, also where they come from. Every model was checked on a photo.

use super::{Camera, Frame, area, camera};

#[rustfmt::skip]
pub const CAMERAS: &[Camera] = &[
    camera("PENTAX 645D", [10646, -3593, -1158, -3329, 11699, 1831, -667, 2874, 6287], &[area((7424, 5552), (48, 30, 7328, 5501))]).white_14(15872),
    camera("PENTAX K-1", [8596, -2981, -639, -4202, 12046, 2431, -685, 1424, 6122], &[area((7392, 4950), (4, 18, 7380, 4932))]),
    camera("PENTAX K-5", [8713, -2833, -743, -4342, 11900, 2772, -722, 1543, 6247], &[area((4992, 3284), (10, 0, 4950, 3284))]),
    camera("PENTAX K-70", [8270, -2117, -1299, -4359, 12953, 1515, -1078, 1933, 5975], &[area((6080, 4064), (56, 28, 6024, 4024))]),
    camera("PENTAX K-x", [8843, -2837, -625, -5025, 12644, 2668, -411, 1234, 7410], &[area((4352, 2868), (0, 0, 4309, 2868))]),
    camera("PENTAX K10D", [9566, -2863, -803, -7170, 15172, 2112, -818, 803, 9705], &[area((3936, 2624), (0, 0, 3896, 2616))]),
    camera("PENTAX KP", [8617, -3228, -1034, -4674, 12821, 2044, -803, 1577, 5728], &[area((6112, 4060), (52, 28, 6032, 4032))]),
    // The camera's own matrix, converted as docs/design.md describes
    camera("PENTAX 645Z", [7574, -2557, -332, -3891, 10260, 3158, -507, 823, 7225], &[Frame { size: (8384, 6208), light: (46, 0, 8326, 6208), crop: (58, 8, 8256, 6192) }]).white_14(16317),
    camera("PENTAX K-1 Mark II", [7576, -2558, -332, -3891, 10260, 3158, -479, 777, 6823], &[area((7392, 4950), (4, 18, 7380, 4932))]),
    camera("PENTAX K-3 Mark III", [6550, -2212, -287, -3891, 10260, 3158, -448, 726, 6380], &[Frame { size: (6304, 4224), light: (24, 34, 6276, 4210), crop: (54, 58, 6192, 4128) }]),
    camera("PENTAX KF", [7457, -2518, -327, -3891, 10260, 3158, -447, 724, 6364], &[area((6080, 4064), (56, 28, 6024, 4024))]),
];
