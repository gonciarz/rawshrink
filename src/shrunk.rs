//! What a shrunk file says about itself and keeps of its original.

use crate::{
    Result,
    container::{is_raw, raw_lists},
    err, fixed, output,
    preview::{Picture, from_jpeg},
    sealed::{NAME, Sealed},
    tiff::{Ifd, Tiff, tags::*},
};

/// Whether rawshrink made the file
pub fn is_shrunk(data: &[u8]) -> Result<bool> {
    let Ok((t, first)) = Tiff::new(data) else {
        return Ok(false);
    };
    match t.ifd(first)?.get(DNG_PRIVATE_DATA) {
        Some(e) => Ok(t.value_bytes(e)?.starts_with(NAME)),
        None => Ok(false),
    }
}

/// Whether `restore` can make the original from a shrunk file
pub fn can_be_restored(file: &[u8]) -> Result<bool> {
    Ok(!kept(file)?.one_way())
}

/// Names of the tags that say what the samples mean and that another program changed, although they must stay as
/// they are. Empty for files of other programs and of versions before 0.5.0, which don't say what the tags were.
pub fn changed_tags(file: &[u8]) -> Result<Vec<String>> {
    if !is_shrunk(file)? {
        return Ok(Vec::new());
    }
    let sealed = kept(file)?;
    let (t, first) = Tiff::new(file)?;
    match &raw_lists(&t, first)?[..] {
        [raw] => Ok(fixed::changed(&t, raw, &sealed.fixed)),
        _ => err("the shrunk file has no sensor data, or more than once"),
    }
}

/// Error if one of these tags was changed, so that the change isn't carried on into a new file
pub fn check_tags(file: &[u8]) -> Result<()> {
    let changed = changed_tags(file)?;
    if changed.is_empty() {
        return Ok(());
    }
    err(format!(
        "another program changed tags that must stay as they are: {}",
        changed.join(", ")
    ))
}

/// The preview of a shrunk file, `None` if it was made without one
pub fn preview(data: &[u8]) -> Result<Option<Picture>> {
    let (t, first) = Tiff::new(data)?;
    let root = t.ifd(first)?;
    match is_raw(&t, &root)? {
        true => Ok(None),
        false => preview_in(&t, &root).map(Some),
    }
}

/// What the file keeps of its original
pub fn kept(data: &[u8]) -> Result<Sealed> {
    let (t, first) = Tiff::new(data)?;
    sealed(&t, &t.ifd(first)?)
}

/// The original's bytes behind the sensor data that no tag names
pub fn trailer(data: &[u8]) -> Result<Vec<u8>> {
    let sealed = kept(data)?;
    Ok(output::sealed_trailer(&sealed.frame(), &sealed).to_vec())
}

pub fn sealed(t: &Tiff, root: &Ifd) -> Result<Sealed> {
    let sealed = match root.get(DNG_PRIVATE_DATA) {
        Some(e) => Sealed::from_bytes(t.value_bytes(e)?)?,
        None => None,
    };
    sealed.ok_or_else(|| {
        "this file has no sealed original metadata: it is an old lossy file, \
         another program made it, or one removed that data"
            .into()
    })
}

pub fn xmp<'a>(t: &Tiff<'a>, root: &Ifd) -> Result<Option<&'a [u8]>> {
    root.get(XMP).map(|e| t.value_bytes(e)).transpose()
}

fn is_jpeg(d: &[u8]) -> bool {
    d.starts_with(b"\xff\xd8")
}

/// The JPEG XL preview of the shrunk file, or the one another program put there
pub fn preview_in(t: &Tiff, root: &Ifd) -> Result<Picture> {
    let d = preview_data(t, root)?;
    if is_jpeg(d) {
        let (p, space) = from_jpeg(d)?;
        Ok(p.into_srgb(space))
    } else {
        Picture::from_jxl(d)
    }
}

fn preview_data<'a>(t: &Tiff<'a>, root: &Ifd) -> Result<&'a [u8]> {
    if is_raw(t, root)? {
        return err("no preview, only sensor data");
    }
    let one = |at, len| match &t.blocks(root, at, len)?[..] {
        [block] => t.bytes(block.start, block.len()),
        _ => err("no preview"),
    };
    one(TILE_OFFSETS, TILE_BYTE_COUNTS)
        .or_else(|_: crate::Error| one(STRIP_OFFSETS, STRIP_BYTE_COUNTS))
}
