//! Packs a file that is already shrunk again, smaller if possible.

use crate::{
    Result,
    compare::compare,
    container::is_raw,
    err, output,
    read::read,
    restore::restore,
    shrunk::{check_tags, kept},
    tiff::{
        Tiff,
        tags::*,
        writer::{Dir, Value, write},
    },
    tiles::{self, EncoderSettings, Tiles},
};

/// Encode the sensor data again and keep what got smaller.
/// Everything else stays as it is, with the changes other programs made.
pub fn repack(data: &[u8], settings: EncoderSettings) -> Result<Vec<u8>> {
    let (t, first) = Tiff::new(data)?;
    let root = t.ifd(first)?;
    let sealed = kept(data)?;
    if sealed.compressed_sha256.is_some() {
        return err("this is a lossy file, its sensor data is never packed again");
    }
    check_tags(data)?;
    // Not if the original can't come back
    let restored = match sealed.one_way() {
        true => None,
        false => Some(restore(data)?),
    };
    let raw = read(data, false)?;
    if raw.digest() != sealed.samples_sha256 {
        return err("the sensor data does not have the checksum of the original");
    }
    let mut tiles = tiles::lossless(&raw, settings)?;

    // Which of the pictures is the sensor data, and how it is stored now
    let subs = t.dirs(&root, SUB_IFDS)?;
    let mut old = None;
    for (i, sub) in subs.iter().enumerate() {
        if t.int(sub, NEW_SUBFILE_TYPE)?.unwrap_or(0) == 0 {
            old = Some((i, sub));
        }
    }
    let mut out = Dir::load(&t, &root)?;
    // In a file without a preview it is in the first list
    let (old, dir) = if is_raw(&t, &root)? {
        (&root, &mut out)
    } else if let (Some((i, old)), Some(Value::Dirs(dirs))) = (old, out.get_mut(SUB_IFDS)) {
        (old, &mut dirs[i])
    } else {
        return err("the shrunk file has no sensor data");
    };
    let mut same_layout = true;
    for (tag, new) in [
        (TILE_WIDTH, tiles.tile),
        (TILE_LENGTH, tiles.tile),
        (ROW_INTERLEAVE, tiles.interleave),
    ] {
        same_layout &= t.int(old, tag)?.unwrap_or(1) as usize == new;
    }
    if same_layout && let Some(Value::Blocks(data)) = dir.remove(TILE_OFFSETS) {
        tiles.keep_smaller(Tiles { data, ..tiles });
    }
    output::set_tiles(dir, tiles);
    let mut file = write(&out, t.le)?;
    file.extend_from_slice(output::sealed_trailer(&sealed.frame(), &sealed));

    // The new file has to give exactly the same as the old one
    let fine = match restored {
        Some(old) => {
            let again = restore(&file)?;
            again.file == old.file && again.xmp == old.xmp
        }
        None => kept(&file)? == sealed && compare(&raw, &read(&file, false)?).identical(),
    };
    if !fine {
        return err("checking the repacked file failed, it is not used");
    }
    Ok(if file.len() < data.len() {
        file
    } else {
        data.to_vec()
    })
}
