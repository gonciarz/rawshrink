//! What `lossless` and `lossy` take from an original besides its sensor data.

use crate::{
    Result,
    container::Container,
    preview::{self, Picture},
    sealed::{Cut, Kind, Sealed},
};

/// The preview for the new file, made from the largest JPEG, and the places of all of them.
/// An original without a JPEG gives a file without a preview.
pub fn previews(data: &[u8], original: &dyn Container) -> Result<(Option<Picture>, Vec<Cut>)> {
    let mut largest: Option<(Picture, preview::Space)> = None;
    let mut cuts = Vec::new();
    for p in original.previews()? {
        let (picture, mut space) = preview::from_jpeg(&data[p.at..p.at + p.len])?;
        if p.adobe_rgb {
            space = preview::Space::AdobeRgb;
        }
        cuts.push(Cut {
            kind: Kind::Preview,
            adobe_rgb: p.adobe_rgb,
            at: p.at,
            len: p.len,
            width: picture.width as u32,
            height: picture.height as u32,
        });
        if largest
            .as_ref()
            .is_none_or(|(l, _)| l.width < picture.width)
        {
            largest = Some((picture, space));
        }
    }
    let picture = largest.map(|(picture, space)| picture.into_srgb(space));
    Ok((picture, cuts))
}

/// Mark a part that won't come back. What stands before the picture of a preview, like EXIF, stays with the kept bytes.
pub fn lose(data: &[u8], cut: &mut Cut) {
    if cut.kind == Kind::Preview {
        let head = preview::head_len(&data[cut.at..cut.at + cut.len]);
        cut.at += head;
        cut.len -= head;
    }
    cut.kind = Kind::Gone;
}

/// The original as a file with this sealed block has to keep it
pub fn without_cuts(data: &[u8], sealed: &Sealed) -> Vec<u8> {
    let mut data = data.to_vec();
    for c in &sealed.cuts {
        data[c.at..c.at + c.len].fill(0);
    }
    data
}
