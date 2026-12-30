# rawshrink

Repacks raw files as DNG 1.7.1 with JPEG XL compressed sensor data. NEF, DNG, CR2 and PEF are provably lossless and
can be turned back into the original format; for other formats see [below](#formats). Rust, [GPL-3.0-only](#licence).

## How much it saves

Space saved with the normal settings. Half of the sample photos save more than this, half save less:

| Original | `lossless` | `lossy` |
|---|---|---|
| NEF, lossless compressed | 19 % | 80 % |
| NEF, lossy compressed by the camera | 14 % | 72 % |
| DNG, mostly phones and compact cameras | 44 % | 85 % |
| CR2, PEF, ORF, RW2, SRW, RAF, CR3 | 16 % | 81 % |

Photos with high ISO tend to save less, because noise is hard to compress. For these NEFs it was 20 % (`lossless`) and 81 % (`lossy`) up to ISO 200, and
13 % and 69 % above ISO 3200 (only 3 photos). The photo itself matters more: at ISO 200 and below, `lossless` saved 6 to 47 %.
Measured on 90 photos of many cameras from [raw.pixls.us](https://raw.pixls.us) and rawdb.dnglab.org.

## Commands

| Command | What it does |
|---|---|
| `rawshrink lossless [OPTIONS] INPUT OUTPUT` | original to a smaller DNG with the same sensor data; [some formats](#formats) can be restored; a file that was shrunk this way is packed again |
| `rawshrink lossy [OPTIONS] INPUT OUTPUT` | original or shrunk file to a much smaller DNG; there is no way back |

For getting originals back and for checks (`rawshrink --help verify`):

| Command | What it does |
|---|---|
| `rawshrink restore INPUT OUTPUT` | a file from `lossless` back to the original format |
| `rawshrink compare INPUT INPUT` | are the sensor data of two files equal? |
| `rawshrink checksum [--prove] INPUT...` | SHA-256 of the uncompressed sensor data |

An existing file is never replaced.

```sh
rawshrink lossless photo.nef photo.dng
rawshrink lossy photo.nef photo_lossy.dng
rawshrink compare photo.nef photo.dng
rawshrink restore photo.dng back.nef

for f in *.nef; do rawshrink lossless "$f" "${f%.nef}.dng"; done    # many files
```

Options for `lossless` and `lossy`. For `lossless` they change size and time, never the sensor data:

| Option | Meaning |
|---|---|
| `--effort N` | how hard to try, 1 (fast) to 10 (very slow), normally 5; more isn't always smaller |
| `--tile N` | width and height of the tiles in pixels, 128 to 2048 in steps of 16, normally 512 |
| `--distance N` | only `lossy`: quality, 0.01 to 25, normally 0.5; smaller is better and gives larger files |

- **Sensor data:** identical, sample by sample. `lossless` reads every new file once, restores it if the format allows that, and
  compares it with the original before it keeps it. How this is proven: [docs/CHECKSUM.md](docs/CHECKSUM.md).
  "Identical" means identical to the camera's file. If the camera saved a NEF in its lossy mode, the rounded values are
  kept exactly, but what the camera rounded away can't come back.
- **Lossy files:** still a raw file, with exposure and white balance to choose later. Keep the original or the shrunk DNG.
  All metadata stays in them, also the serial number and the GPS position. `rawshrink checksum` shows whether the compressed
  sensor data is unchanged, and the checksum of the original.
- **Lossy files of phones** (three colors per pixel) have a white level for each color, as DNG allows. Programs that use LibRaw get the right
  colors, but may show them about one stop too dark.
- **Metadata:** `restore` gives back every byte of the original outside the previews.
- **Preview:** the camera's largest JPEG is converted to a JPEG XL of the same size in pixels, with hardly visible loss (a little more in lossy files).
  The JPEG itself is not kept; `restore` makes a new JPEG from the JPEG XL, because the original format needs one. An original without a JPEG gives a DNG without a
  preview, and `restore` then gives back every single byte.
- **XMP:** other programs may edit it in the shrunk DNG. Packing again keeps it, `restore` writes it to
  `photo.nef.xmp`.
- **Fixed tags:** other programs must not change what gives the sensor data its meaning, such as black and white level or the mosaic.
  `checksum` and `compare` name such changes, `lossless` and `lossy` refuse the file, and `restore` still gives back the original.

## Formats

| Format | `lossless` | `restore` | `lossy` |
|---|---|---|---|
| Nikon NEF, DNG, Canon CR2, Pentax PEF | yes | yes | yes |
| Olympus ORF, Panasonic RW2, Samsung SRW | yes | **no** | yes |
| Fujifilm RAF, compressed or 16 bits per pixel | no | no | yes, if the camera is listed |
| Canon CR3 | no, hardly smaller | no | yes, if the camera is listed |

**Keep the original of an ORF, RW2 or SRW if you may need it.** rawshrink can read their coding but not write it, and says so
when it makes such a file. For these formats exact reading isn't proven by encoding again; it was checked against LibRaw on
sample files. The cameras are listed in [src/camera](src/camera), and only the sizes of photo listed there work, or those whose file says which part is shown. `checksum` and
`compare` work with more cameras than that, also with CR3.

Works with compressed NEF (lossless or lossy, 12 and 14 bit) of 51 Nikon models from the D200 to the D850, listed in
[src/camera/nikon.rs](src/camera/nikon.rs), with uncompressed NEF of the same models, and with DNG that is uncompressed or has
lossless JPEG in one strip (the older compression that JPEG XL replaces here), tested with the Samsung S22 Ultra and S23 Ultra and with samples of many phones. Nikon's Z cameras and High
Efficiency are not supported yet, nor is a file with several raw pictures. What it can't read exactly is refused.
DNGs in which the camera itself already used JPEG XL are refused by `lossless`; `lossy` takes them if that was without loss. Programs that read the result need DNG 1.7
with JPEG XL.

`lossy` refuses DNGs that ask programs to correct the stored values (`OpcodeList1`), for example the vignetting of the Ricoh GR II.
`lossless` works with them. Dead pixels are no problem: `lossy` fills the marked ones from their neighbours.

## Build

Needs Rust 1.92, CMake and a C++ compiler (libjxl is built from its source and linked in).

```sh
cargo build --release
```

How the code works, and how to add a camera or a format: [docs/design.md](docs/design.md).

Gentoo: the package is in `dist/gentoo`, see the first lines of `dist/gentoo/package.py`.

## Licence

Copyright (C) 2026 Robert Gonciarz

rawshrink is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License
version 3, and no other version, as published by the Free Software Foundation. It comes without any warranty. The full text is in [COPYING](COPYING).

Parts by others keep their own licences: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Acknowledgements

- [nef-compactor](https://github.com/pimlu/nef-compactor) (MIT): the Nikon codec is its code, see
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- [flashraw](https://crates.io/crates/flashraw-codecs) (MIT OR Apache-2.0): decoders for CR3, RAF, ORF, RW2 and SRW.
- [nefcomp](https://github.com/missingno7/nefcomp), [dngconv](https://github.com/jkobierczynski/dngconv) and
  [dnglab](https://github.com/dnglab/dnglab): inspiration for the design. No code from these projects is used.
