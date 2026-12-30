//! JPEG XL decoder for tiles of a DNG. The encoder is in `tiles`; it is another library, so that
//! the check of a new file doesn't rely on the one that wrote it.

use crate::{Result, err, layout::Block};

pub fn decode(d: &[u8], channels: usize) -> Result<Block> {
    let image = jxl_oxide::JxlImage::builder()
        .read(std::io::Cursor::new(d))
        .map_err(|e| format!("JPEG XL: {e}"))?;
    let meta = &image.image_header().metadata;
    let max = ((1u32 << meta.bit_depth.bits_per_sample().min(16)) - 1) as f32;
    let xyb = meta.xyb_encoded;
    let frame = image.render_frame(0).map_err(|e| format!("JPEG XL: {e}"))?;
    let mut stream = frame.stream();
    let (w, h, c) = (
        stream.width() as usize,
        stream.height() as usize,
        stream.channels() as usize,
    );
    if c != channels {
        return err(format!(
            "JPEG XL tile has {c} channels instead of {channels}"
        ));
    }
    let mut values = vec![0f32; w * h * c];
    if stream.write_to_buffer(&mut values) != values.len() {
        return err("JPEG XL tile is incomplete");
    }
    // Lossless tiles hold whole numbers; anything else shows lossy data
    let mut lossy = xyb;
    let samples = values
        .iter()
        .map(|v| {
            let v = v * max;
            lossy |= (v - v.round()).abs() > 0.02;
            v.round().clamp(0.0, 65535.0) as u16
        })
        .collect();
    Ok(Block {
        lossy,
        ..Block::new(w * c, h, samples)
    })
}
