//! DNG: carries everything itself, its tags are copied.

use super::{Container, DngTags, PreviewAt, Sensor, tiff_based::TiffBased};
use crate::{Result, raw::Raw, tiff::tags::compression};

pub struct Dng<'a>(pub TiffBased<'a>);

impl Container for Dng<'_> {
    fn frames(&self) -> usize {
        self.0.frames()
    }

    fn sensor(&self, frame: usize) -> Result<Sensor> {
        self.0.sensor_with(frame, |kind, bits, layout| match kind {
            compression::NONE => self.0.plain(frame, bits, layout).map(Some),
            _ => Ok(None),
        })
    }

    fn previews(&self) -> Result<Vec<PreviewAt>> {
        self.0.previews()
    }

    fn dng_tags(&self, _: &Raw) -> Result<DngTags> {
        self.0.kept_tags()
    }
}
