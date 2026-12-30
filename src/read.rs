//! From a file to its frame of samples.

use rayon::prelude::*;

use crate::{
    Result,
    codec::Codec,
    container::{self, Container, Sensor},
    err,
    raw::{Proof, Raw},
};

/// Read the only frame of a file
pub fn read(data: &[u8], prove: bool) -> Result<Raw> {
    read_only_frame(data, &*container::open(data)?, prove)
}

pub(crate) fn read_only_frame(data: &[u8], file: &dyn Container, prove: bool) -> Result<Raw> {
    match file.frames() {
        1 => decode(data, &file.sensor(0)?, prove),
        0 => err("found no raw image that can be read"),
        n => err(format!(
            "the file holds {n} raw images, only files with one are supported yet"
        )),
    }
}

/// Decode one frame
pub(crate) fn decode(data: &[u8], sensor: &Sensor, prove: bool) -> Result<Raw> {
    let Sensor { codec, layout, .. } = sensor;
    let blocks = layout
        .parts
        .par_iter()
        .map(|part| match data.get(part.clone()) {
            Some(coded) => codec.decode(coded, layout.tile, prove),
            None => err("file is cut short: sensor data is missing"),
        })
        .collect::<Result<Vec<_>>>()?;

    let proof = if blocks.iter().any(|b| b.proof == Proof::None) {
        Proof::None
    } else {
        let same = |b: &_| Proof::ReencodedIdentical == *b;
        Proof::of(true, blocks.iter().map(|b| b.proof).all(|p| same(&p)))
    };
    let coded = blocks.iter().zip(&layout.parts);
    let coded = coded.map(|(b, part)| part.start + b.coded.start..part.start + b.coded.end);
    let mut raw = Raw {
        width: layout.frame.width,
        height: layout.frame.height,
        channels: layout.frame.channels,
        bits: sensor.bits,
        compression: codec.name(),
        lossy: sensor.lossy || blocks.iter().any(|b| b.lossy),
        proof,
        cfa: sensor.cfa.clone(),
        linearization: sensor.linearization.clone(),
        white: sensor.white.clone(),
        coded: coded.collect(),
        ..Raw::default()
    };
    raw.samples = layout.assemble(blocks)?;
    if let Codec::Nikon(params) = codec {
        raw.rounded = params.rounded();
        raw.linearization = params.linearization(&raw.samples);
    }
    if let (Codec::Foreign(coding), [part]) = (codec, &layout.parts[..]) {
        raw.rounded = coding.rounded(&data[part.clone()]);
        // The library doesn't notice all damage. Panasonic stores larger values at the borders
        if !coding.exceeds_bits() && raw.samples.iter().any(|s| u32::from(*s) >> raw.bits != 0) {
            return err("the sensor data is damaged: values beyond its bits");
        }
    }
    Ok(raw)
}
