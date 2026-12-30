//! Canon models whose raws can become a DNG, one line for each. Not formatted by rustfmt, which would make five of it.
//!
//! camera(model as the camera writes it, color matrix, &[area(size, (left, top, width, height)), one for each size of photo])
//! What the numbers mean: `Camera` and `Frame` in `camera.rs`, also where they come from. Every model was checked on a photo,
//! only the colors of R5 Mark II and R8 were not: their samples have no JPEG.

use super::{Camera, area, camera};

#[rustfmt::skip]
pub const CAMERAS: &[Camera] = &[
    camera("Canon EOS 1200D", [6461, -907, -882, -4300, 12184, 2378, -819, 1944, 5931], &[area((5344, 3516), (142, 52, 5202, 3464))]).white_14(14274),
    camera("Canon EOS 20D", [6599, -537, -891, -8071, 15783, 2424, -1983, 2234, 7462], &[area((3596, 2360), (74, 12, 3522, 2348))]),
    camera("Canon EOS 350D DIGITAL", [6018, -617, -965, -8645, 15881, 2975, -1530, 1719, 7642], &[area((3516, 2328), (42, 14, 3474, 2314))]),
    camera("Canon EOS 5D", [6347, -479, -972, -8297, 15954, 2480, -1968, 2131, 7649], &[area((4476, 2954), (90, 34, 4386, 2920))]).white_12(3692),
    camera("Canon EOS 5D Mark II", [4716, 603, -830, -7798, 15474, 2480, -1496, 1937, 6651], &[area((5792, 3804), (158, 52, 5634, 3752))]).white_14(15600),
    camera("Canon EOS 5D Mark III", [6722, -635, -963, -4287, 12460, 2028, -908, 2162, 5668], &[area((5920, 3950), (122, 80, 5796, 3870))]).white_14(15488),
    camera("Canon EOS 5D Mark IV", [6446, -366, -864, -4436, 12204, 2513, -952, 2496, 6348], &[area((6880, 4544), (136, 42, 6744, 4502))]),
    camera("Canon EOS 5DS", [6250, -711, -808, -5153, 12794, 2636, -1249, 2198, 5610], &[area((8896, 5920), (160, 64, 8736, 5856))]).white_14(15510),
    camera("Canon EOS 6D", [7034, -804, -1014, -4420, 12564, 2058, -851, 1994, 5758], &[area((5568, 3708), (72, 38, 5496, 3670))]).white_14(15490),
    camera("Canon EOS 750D", [6362, -823, -847, -4426, 12109, 2616, -743, 1857, 5635], &[area((6096, 4056), (72, 34, 6024, 4022))]).white_14(13966),
    camera("Canon EOS 7D", [6844, -996, -856, -3876, 11761, 2396, -593, 1772, 6198], &[area((5360, 3516), (158, 52, 5202, 3464))]).white_14(13584),
    camera("Canon EOS 80D", [7457, -671, -937, -4849, 12495, 2643, -1213, 2354, 5492], &[area((6288, 4056), (264, 34, 6024, 4022))]),
    camera("Canon EOS-1D Mark II N", [6240, -466, -822, -8180, 15825, 2500, -1801, 1938, 8042], &[area((3596, 2360), (74, 12, 3522, 2348))]).white_12(3712),
    camera("Canon EOS-1D Mark IV", [6014, -220, -795, -4109, 12014, 2361, -561, 1824, 5787], &[area((5120, 3318), (142, 46, 4916, 3272))]).white_14(15280),
    camera("Canon EOS-1D X Mark II", [7596, -978, -967, -4808, 12571, 2503, -1398, 2567, 5752], &[area((5568, 3708), (72, 38, 5496, 3670))]),
    camera("Canon PowerShot S100", [7968, -2565, -636, -2873, 10697, 2513, 180, 667, 4211], &[area((4160, 3124), (104, 12, 4048, 3047))]),
    camera("Canon EOS M50", [8532, -701, -1167, -4095, 11879, 2508, -797, 2424, 7010], &[]), // dcraw, there named with the M5
    // Matrix calculated from sensitivities that Weta Digital measured (rawtoaces-data).
    // The files say which part of the frame is shown.
    camera("Canon EOS 250D", [5348, 395, -753, -4610, 11529, 2620, -1170, 2486, 5398], &[]), // measured as 200D II, its other name
    camera("Canon EOS R", [4736, 385, -638, -4741, 11776, 2508, -1575, 3133, 5899], &[]),
    camera("Canon EOS R5", [5996, -315, -868, -5008, 12072, 2469, -1225, 2045, 5292], &[]),
    camera("Canon EOS R5m2", [6040, -379, -871, -5202, 12252, 2472, -1470, 2410, 6198], &[]),
    camera("Canon EOS R6", [5714, -148, -792, -4854, 11871, 2519, -1453, 2658, 5805], &[]),
    camera("Canon EOS R6m2", [5953, -321, -864, -4997, 12066, 2464, -1516, 2662, 6337], &[]),
    camera("Canon EOS R8", [5953, -321, -864, -4997, 12066, 2464, -1516, 2662, 6337], &[]), // sensor of the R6 Mark II
    camera("Canon EOS R10", [5863, 226, -816, -4658, 11644, 2555, -1145, 2478, 5056], &[]),
    camera("Canon EOS R50", [5863, 226, -816, -4658, 11644, 2555, -1145, 2478, 5056], &[]), // sensor of the R10
    camera("Canon EOS RP", [5486, -142, -779, -5048, 12069, 2506, -1390, 2440, 5609], &[]),
];
