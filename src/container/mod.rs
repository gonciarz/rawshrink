//! Containers: where a file keeps its sensor data, metadata and previews.

use crate::{
    Result,
    codec::Codec,
    layout::Layout,
    raw::Raw,
    tiff::{Tiff, tags::MAKE, writer::DngTags},
};

mod canon;
mod common;
mod dng;
mod fujifilm;
mod nef;
mod olympus;
mod panasonic;
mod pentax;
mod samsung;
mod tiff_based;

pub use tiff_based::{is_raw, raw_lists};

/// Everything needed to read one frame
pub struct Sensor {
    pub layout: Layout,
    pub codec: Codec,
    pub bits: u32,
    /// The file says that its samples were compressed with loss
    pub lossy: bool,
    pub cfa: Vec<u32>,
    pub linearization: Vec<u32>,
    /// White level of each channel, only in DNGs
    pub white: Vec<u32>,
}

/// A JPEG preview outside the MakerNote
pub struct PreviewAt {
    pub at: usize,
    pub len: usize,
    /// It has the colors of Adobe RGB without saying so
    pub adobe_rgb: bool,
}

pub trait Container {
    /// Number of raw images
    fn frames(&self) -> usize;
    fn sensor(&self, frame: usize) -> Result<Sensor>;
    fn previews(&self) -> Result<Vec<PreviewAt>>;
    fn dng_tags(&self, raw: &Raw) -> Result<DngTags>;
}

pub fn open(data: &[u8]) -> Result<Box<dyn Container + '_>> {
    // Files that aren't TIFFs, or call themselves something else
    if canon::Cr3::is(data) {
        return Ok(Box::new(canon::Cr3::new(data)?));
    } else if fujifilm::Raf::is(data) {
        return Ok(Box::new(fujifilm::Raf::new(data)));
    } else if olympus::Orf::is(data) {
        return Ok(Box::new(olympus::Orf::new(data)?));
    } else if panasonic::Rw2::is(data) {
        return Ok(Box::new(panasonic::Rw2::new(data)?));
    }
    let (tiff, first) = Tiff::new(data)?;
    let file = tiff_based::TiffBased::new(tiff, first)?;
    Ok(if file.is_dng() {
        Box::new(dng::Dng(file))
    } else if file.is_nikon()? {
        Box::new(nef::Nef(file))
    } else if data.get(8..10) == Some(b"CR") {
        Box::new(canon::Cr2::new(tiff, first)?)
    } else if let Some(pef) = pentax::Pef::new(tiff, first)? {
        Box::new(pef)
    } else if file.text(MAKE)?.starts_with("SAMSUNG") {
        Box::new(samsung::Srw::new(tiff, first)?)
    } else {
        Box::new(file)
    })
}
