//! Olympus models whose raws can become a DNG, one line for each. Not formatted by rustfmt, which would make five of it.
//!
//! camera(model as the camera writes it, color matrix, &[area(size, (left, top, width, height)), one for each size of photo])
//! What the numbers mean: `Camera` and `Frame` in `camera.rs`, also where they come from. Every model was checked on a photo.

use super::{Camera, area, camera};

#[rustfmt::skip]
pub const CAMERAS: &[Camera] = &[
    camera("E-3", [9487, -2875, -1115, -7533, 15606, 2010, -1618, 2100, 7389], &[area((3720, 2800), (0, 0, 3720, 2800))]).white_12(3993),
    camera("E-5", [11200, -3783, -1325, -4576, 12593, 2206, -695, 1742, 7504], &[area((4100, 3084), (0, 0, 4096, 3084))]).white_12(3820),
    camera("E-M5", [8380, -2630, -639, -2887, 10725, 2496, -627, 1427, 5438], &[area((4640, 3472), (0, 0, 4640, 3472))]).white_12(4065),
    camera("PEN-F", [9476, -3182, -765, -2613, 10958, 1893, -449, 1315, 5268], &[area((5200, 3904), (0, 0, 5200, 3904))]),
    camera("TG-4", [11426, -4159, -1126, -2066, 10678, 1593, -120, 1327, 4998], &[area((4640, 3472), (0, 0, 4624, 3472))]),
    camera("XZ-1", [10901, -4095, -1074, -1141, 9208, 2293, -62, 1417, 5158], &[area((3680, 2760), (0, 0, 3680, 2760))]),
    // From dcraw; the files say which part of the frame is shown
    camera("E-M1MarkII", [9383, -3170, -763, -2457, 10702, 2020, -384, 1236, 5552], &[]),
    camera("E-M1X", [9383, -3170, -763, -2457, 10702, 2020, -384, 1236, 5552], &[]), // as the E-M1 Mark II, whose matrix fits better than its own
    camera("E-M5MarkII", [9422, -3258, -711, -2655, 10898, 2015, -512, 1354, 5512], &[]),
    // The camera's own matrix, converted as docs/design.md describes
    camera("E-M5MarkIII", [11424, -4494, -1209, -4505, 12862, 1304, -349, 596, 4910], &[]),
    camera("E-P7", [10479, -3970, -1064, -3951, 12236, 1395, -309, 746, 5104], &[]),
    camera("OM-1", [8383, -3051, -861, -4895, 13004, 1514, -445, 555, 5707], &[]),
    camera("OM-1MarkII", [8927, -3252, -963, -4633, 12942, 1343, -349, 516, 5644], &[]),
    camera("OM-3", [8871, -3270, -969, -5184, 13338, 1460, -434, 435, 6013], &[]),
    camera("OM-5", [10334, -3859, -956, -4138, 12020, 1757, -199, 313, 5498], &[]),
    camera("OM-5MarkII", [10571, -4062, -1091, -4326, 12543, 1441, -282, 563, 5121], &[]),
    camera("TG-6", [8539, -1961, -1064, -3665, 11895, 1459, -605, 1279, 5329], &[]),
    camera("TG-7", [9563, -2694, -1260, -3521, 11598, 1606, -548, 1185, 5150], &[]),
];
