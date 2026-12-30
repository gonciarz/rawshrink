//! The commands: each calls the library and says what came out.
//! `false` means: no error, but different, changed or not proven.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use rawshrink::{
    EncoderSettings, Result, can_be_restored, changed_tags,
    compare::{self, Difference},
    lossless, lossy,
    raw::{Proof, Raw},
    restore::restore,
};

use super::files::{load, load_bytes, load_for, must_be_new, read_named, save};

fn report(input: &Path, output: &Path, sizes: (usize, usize), checked: &str) {
    println!(
        "{} -> {}: {} -> {} bytes ({:.1} %), {checked}",
        input.display(),
        output.display(),
        sizes.0,
        sizes.1,
        100.0 * sizes.1 as f64 / sizes.0 as f64
    );
}

pub fn lossless_file(input: &Path, output: &Path, settings: EncoderSettings) -> Result<()> {
    let (data, name) = load_for(input, output)?;
    let new = lossless::shrink(&data, &name, settings)?;
    save(output, &new, input)?;
    let way_back = can_be_restored(&new)?;
    let checked = if new == data {
        "copied, not smaller with these settings"
    } else if way_back {
        "restored and checked"
    } else {
        "sensor data checked"
    };
    report(input, output, (data.len(), new.len()), checked);
    if !way_back {
        println!("  this file can't be restored to the original format");
    }
    Ok(())
}

pub fn lossy_file(input: &Path, output: &Path, settings: lossy::Settings) -> Result<()> {
    let (data, name) = load_for(input, output)?;
    let new = lossy::shrink(&data, &name, settings)?;
    save(output, &new.file, input)?;
    let error = 100.0 * new.error;
    let checked = format!("checked; with loss: average error {error:.2} % of white");
    report(input, output, (data.len(), new.file.len()), &checked);
    Ok(())
}

pub fn restore_file(input: &Path, output: &Path) -> Result<()> {
    let (data, _) = load_for(input, output)?;
    let r = restore(&data)?;
    let mut side = output.as_os_str().to_os_string();
    side.push(".xmp");
    let side = PathBuf::from(side);
    if r.xmp.is_some() {
        must_be_new(&side)?;
    }
    save(output, &r.file, input)?;
    println!(
        "{} -> {}: sensor data and metadata checked",
        input.display(),
        output.display()
    );
    if let Some(xmp) = r.xmp {
        save(&side, &xmp, input)?;
        println!("  edited XMP: {}", side.display());
    }
    if !r.changed_tags.is_empty() {
        println!(
            "  another program changed tags of the shrunk file, the original has the right ones: {}",
            r.changed_tags.join(", ")
        );
    }
    if r.preview_missing {
        println!("  the shrunk file has no readable preview, the new one is grey");
    }
    Ok(())
}

/// Write the bytes the checksum covers to stdout
pub fn dump(file: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    let mut res = Ok(());
    load(file, false)?.for_bytes(|b| {
        if res.is_ok() {
            res = out.write_all(b);
        }
    });
    res?;
    Ok(out.flush()?)
}

pub fn checksum(file: &str, prove: bool) -> Result<bool> {
    let data = load_bytes(file)?;
    let r = rawshrink::read(&data, prove)?;
    let note = match r.proof {
        _ if r.lossy => ", LOSSY",
        Proof::ReencodedIdentical => ", decoding proven: re-encoding gives the file's own bytes",
        Proof::ReencodedDifferent => ", NOT PROVEN: re-encoding gives other bytes",
        Proof::None if prove => ", no re-encoding proof for this compression, use compare",
        Proof::None => "",
    };
    println!("{}  {file}", r.sha256());
    eprintln!(
        "  {}x{}x{}, {}{note}",
        r.width, r.height, r.channels, r.compression
    );
    let mut good = r.proof != Proof::ReencodedDifferent;
    if r.lossy {
        good &= lossy_checksums(&data)?;
    }
    good &= tags_unchanged(file, &data);
    Ok(good)
}

/// Whether the tags that must not change are as rawshrink wrote them; says so if not
fn tags_unchanged(name: &str, data: &[u8]) -> bool {
    match changed_tags(data) {
        Ok(tags) if tags.is_empty() => true,
        Ok(tags) => {
            println!(
                "{name}: another program CHANGED tags that say what the samples mean: {}",
                tags.join(", ")
            );
            false
        }
        Err(e) => {
            println!("{name}: can't tell whether another program changed its tags: {e}");
            false
        }
    }
}

fn lossy_checksums(data: &[u8]) -> Result<bool> {
    let sums = lossy::checksums(data)?;
    let state = match sums.unchanged {
        Some(true) => "unchanged since rawshrink made the file",
        Some(false) => "CHANGED since rawshrink made the file",
        None => "the file has no checksum to compare it with",
    };
    println!("  compressed {}, {state}", sums.compressed);
    if let Some(original) = sums.original {
        println!("  original   {original}");
    }
    Ok(sums.unchanged != Some(false))
}

pub fn compare(a: &str, b: &str) -> Result<bool> {
    let mut good = true;
    let mut load = |name: &str| {
        let data = load_bytes(name)?;
        let raw = read_named(name, &data, true)?;
        good &= tags_unchanged(name, &data);
        Ok::<_, rawshrink::Error>(raw)
    };
    let (ra, rb) = (load(a)?, load(b)?);
    println!("A  {}  {a}\nB  {}  {b}", ra.sha256(), rb.sha256());
    let result = compare::files(ra, rb);
    let (ra, rb, d) = (&result.a, &result.b, &result.difference);
    if result.linear {
        println!(
            "compared after linearization table and white level, because a lossy file has its own"
        );
    }
    if !d.same_shape {
        println!(
            "DIFFERENT: {}x{}x{} against {}x{}x{}",
            ra.width, ra.height, ra.channels, rb.width, rb.height, rb.channels
        );
        return Ok(false);
    }
    for (name, r) in [("A", ra), ("B", rb)] {
        if r.proof == Proof::ReencodedIdentical {
            println!("{name}: decoding proven, re-encoding gives the file's own bytes");
        }
    }
    for (name, r) in [("A", ra), ("B", rb)] {
        if r.rounded {
            println!(
                "{name}: the camera saved this file in lossy mode; its values are compared as they are stored"
            );
        }
    }
    report_difference(d, ra);
    Ok(d.identical() && good)
}

fn report_difference(d: &Difference, a: &Raw) {
    if !d.same_cfa {
        println!("mosaic pattern differs");
    }
    if !d.same_linearization {
        println!("linearization table differs");
    }
    let n = a.samples.len();
    if d.identical() {
        println!("IDENTICAL: all {n} samples are equal");
        return;
    }
    println!(
        "DIFFERENT: {} of {n} samples ({:.3} %), from {} to {:+}, rms {:.3}",
        d.differing,
        100.0 * d.differing as f64 / n as f64,
        d.min,
        d.max,
        d.rms
    );
    if let Some((y, x, c, va, vb)) = d.first {
        println!("first at row {y}, column {x}, channel {c}: {va} against {vb}");
    }
}
