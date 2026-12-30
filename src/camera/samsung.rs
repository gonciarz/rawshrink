//! Samsung models whose raws can become a DNG, one line for each. Not formatted by rustfmt, which would make five of it.
//!
//! camera(model as the camera writes it, color matrix, &[area(size, (left, top, width, height)), one for each size of photo])
//! What the numbers mean: `Camera` and `Frame` in `camera.rs`, also where they come from. Every model was checked on a photo.

use super::{Camera, area, camera};

#[rustfmt::skip]
pub const CAMERAS: &[Camera] = &[
    camera("EK-GN120", [7557, -2522, -739, -4679, 12949, 1894, -840, 1777, 5311], &[area((5546, 3714), (0, 0, 5536, 3696))]),
    camera("NX mini", [5222, -1196, -550, -6540, 14649, 2009, -1666, 2819, 5657], &[area((5664, 3710), (96, 18, 5544, 3692))]),
    camera("NX1", [10686, -4042, -1052, -3595, 13238, 276, -464, 1259, 5931], &[area((6496, 4336), (0, 0, 6496, 4336))]),
    camera("NX30", [7557, -2522, -739, -4679, 12949, 1894, -840, 1777, 5311], &[area((5546, 3714), (0, 0, 5536, 3696))]),
    camera("NX500", [10686, -4042, -1052, -3595, 13238, 276, -464, 1259, 5931], &[area((6496, 4336), (0, 0, 6496, 4336))]),
    camera("NX300", [7557, -2522, -739, -4679, 12949, 1894, -840, 1777, 5311], &[area((5546, 3714), (0, 0, 5536, 3696))]), // dcraw, there named with the NX30
];
