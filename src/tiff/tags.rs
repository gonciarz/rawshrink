//! Names of the tags that the code uses, as in the TIFF, EXIF and DNG specifications.

pub const NEW_SUBFILE_TYPE: u16 = 254;
pub const IMAGE_WIDTH: u16 = 256;
pub const IMAGE_LENGTH: u16 = 257;
pub const BITS_PER_SAMPLE: u16 = 258;
pub const COMPRESSION: u16 = 259;
pub const PHOTOMETRIC: u16 = 262;
pub const MAKE: u16 = 271;
pub const MODEL: u16 = 272;
pub const FILL_ORDER: u16 = 266;
pub const STRIP_OFFSETS: u16 = 273;
pub const SAMPLES_PER_PIXEL: u16 = 277;
pub const ROWS_PER_STRIP: u16 = 278;
pub const STRIP_BYTE_COUNTS: u16 = 279;
pub const PLANAR_CONFIG: u16 = 284;
pub const TILE_WIDTH: u16 = 322;
pub const TILE_LENGTH: u16 = 323;
pub const TILE_OFFSETS: u16 = 324;
pub const TILE_BYTE_COUNTS: u16 = 325;
pub const SUB_IFDS: u16 = 330;
pub const SAMPLE_FORMAT: u16 = 339;
pub const JPEG_OFFSET: u16 = 513;
pub const JPEG_LENGTH: u16 = 514;
pub const XMP: u16 = 700;
pub const CFA_REPEAT: u16 = 33421;
pub const CFA_PATTERN: u16 = 33422;

pub const EXIF_IFD: u16 = 34665;
pub const GPS_IFD: u16 = 34853;
pub const INTEROP_IFD: u16 = 40965;
pub const MAKER_NOTE: u16 = 37500;
pub const COLOR_SPACE: u16 = 40961;
pub const EXIF_CFA_PATTERN: u16 = 41730;
pub const BODY_SERIAL_NUMBER: u16 = 42033;
pub const LENS_SPECIFICATION: u16 = 42034;
pub const LENS_MODEL: u16 = 42036;

pub const DNG_VERSION: u16 = 50706;
pub const DNG_BACKWARD_VERSION: u16 = 50707;
pub const UNIQUE_CAMERA_MODEL: u16 = 50708;
pub const CFA_PLANE_COLOR: u16 = 50710;
pub const CFA_LAYOUT: u16 = 50711;
pub const LINEARIZATION_TABLE: u16 = 50712;
pub const BLACK_LEVEL_REPEAT: u16 = 50713;
pub const BLACK_LEVEL: u16 = 50714;
pub const BLACK_LEVEL_DELTA_H: u16 = 50715;
pub const BLACK_LEVEL_DELTA_V: u16 = 50716;
pub const WHITE_LEVEL: u16 = 50717;
pub const DEFAULT_CROP_ORIGIN: u16 = 50719;
pub const DEFAULT_CROP_SIZE: u16 = 50720;
pub const COLOR_MATRIX_1: u16 = 50721;
pub const AS_SHOT_NEUTRAL: u16 = 50728;
pub const CAMERA_SERIAL_NUMBER: u16 = 50735;
pub const LENS_INFO: u16 = 50736;
pub const DNG_PRIVATE_DATA: u16 = 50740;
pub const CALIBRATION_ILLUMINANT_1: u16 = 50778;
pub const ORIGINAL_FILE_NAME: u16 = 50827;
pub const RAW_DATA_UNIQUE_ID: u16 = 50781;
pub const ACTIVE_AREA: u16 = 50829;
pub const MASKED_AREAS: u16 = 50830;
pub const EXTRA_CAMERA_PROFILES: u16 = 50933;
pub const PREVIEW_COLOR_SPACE: u16 = 50970;
pub const ROW_INTERLEAVE: u16 = 50975;
pub const OPCODE_LIST_1: u16 = 51008;
pub const OPCODE_LIST_2: u16 = 51009;
pub const OPCODE_LIST_3: u16 = 51022;
pub const COLUMN_INTERLEAVE: u16 = 52547;
pub const JXL_DISTANCE: u16 = 52553;

/// Values of [`COMPRESSION`]
pub mod compression {
    pub const NONE: u32 = 1;
    pub const LOSSLESS_JPEG: u32 = 7;
    pub const NIKON: u32 = 34713;
    pub const JPEG_XL: u32 = 52546;
    pub const PENTAX: u32 = 65535;
}

/// Values of [`PHOTOMETRIC`]
pub mod photometric {
    pub const RGB: u16 = 2;
    pub const MOSAIC: u16 = 32803;
    pub const LINEAR_RAW: u16 = 34892;
}
