//! Help texts and options.

use rawshrink::{Result, lossy};

pub const USAGE: &str = "usage:
  rawshrink lossless [OPTIONS] INPUT OUTPUT  raw to a smaller DNG with the same sensor data
  rawshrink lossy [OPTIONS] INPUT OUTPUT     raw to a much smaller DNG, with a small loss

A lossless DNG from NEF, DNG, CR2 or PEF can be restored to the original format. One from ORF, RW2 or
SRW can't, so keep the original if you may need it. CR3 and RAF are for lossy only.
INPUT can also be a file from `rawshrink lossless`. An existing file is never replaced.

options:
  --distance N  only lossy: quality, 0.01 to 25, normally 0.5; smaller is better, but larger files
  --effort N    how hard to try, 1 (fast) to 10 (very slow), normally 5; more isn't always smaller
  --tile N      width and height of the tiles in pixels, 128 to 2048 in steps of 16, normally 512

Getting originals back and checking files: rawshrink --help verify";

pub const USAGE_VERIFY: &str = "usage:
  rawshrink restore INPUT OUTPUT         a file from `rawshrink lossless` back to the original format
  rawshrink compare INPUT INPUT          compare the sensor data of two files
  rawshrink checksum [--prove] INPUT...  SHA-256 of the uncompressed sensor data; --prove: encode it
                                         again and check that this gives the file's own bytes.
                                         Lossy files: also of the compressed data, whether that is
                                         unchanged, and the checksum of the original
  rawshrink checksum --dump INPUT        write the bytes the checksum covers to stdout

restore also writes OUTPUT.xmp if the XMP was edited. An existing file is never replaced.

exit status: 0 = fine or identical, 1 = different, changed or not proven, 2 = error";

pub fn no_options(args: &[&str]) -> Result<()> {
    match args.iter().find(|a| a.starts_with('-')) {
        Some(a) => Err(format!("unknown option {a}, see rawshrink --help").into()),
        None => Ok(()),
    }
}

/// Take the options of `lossless` and `lossy` out of the arguments
pub fn encoder_options<'a>(
    args: &[&'a str],
    with_loss: bool,
) -> Result<(lossy::Settings, Vec<&'a str>)> {
    fn number<T: std::str::FromStr>(option: &str, value: Option<&&str>) -> Result<T> {
        let number = value.and_then(|v| v.parse().ok());
        number.ok_or_else(|| format!("{option} needs a number").into())
    }
    let (mut settings, mut rest) = (lossy::Settings::default(), Vec::new());
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match *a {
            "--effort" => settings.encoder.effort = number(a, args.next())?,
            "--tile" => settings.encoder.tile = number(a, args.next())?,
            "--distance" if with_loss => settings.distance = number(a, args.next())?,
            a => rest.push(a),
        }
    }
    settings.check()?;
    Ok((settings, rest))
}
