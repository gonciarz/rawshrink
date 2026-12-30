# Design

How rawshrink works inside, for people who want to read or change the code. What it does and how to use it:
[README](../README.md). What the checksum covers and how files are proven: [CHECKSUM.md](CHECKSUM.md).

## Principles

- **Exact or refused.** What can't be read exactly is an error, never a guess.
- **Checked before it is kept.** Every new file is read again and compared with its original. It is written under a temporary name
  and renamed only after that. An existing file is never replaced.
- **Small parts that combine.** Containers, layouts and codecs are separate. There is no code for single cameras.
- **Standard output.** The result is a normal DNG 1.7.1. What only rawshrink understands is in one private tag, which other programs skip.

## Sealed, fixed and editable parts

| Part | Contents | Rule |
|---|---|---|
| Sealed | sensor samples; the original's bytes without sensor data and previews | content never changes |
| Fixed | the normal tags that say what the samples mean: size, compression, interleaving, mosaic, `LinearizationTable`, black and white level, `ActiveArea`, `MaskedAreas`, opcode lists; all of them in [src/fixed.rs](../src/fixed.rs) | must not change, or the picture is wrong although the samples are right |
| Editable | all other normal tags, such as XMP, EXIF, orientation, color profiles, default crop; the preview | other programs may change them; packing again keeps the changes |

So metadata is in the file twice: sealed, for `restore`, and as normal tags, for all other programs. `restore` takes the original's
metadata only from the sealed copy. If the XMP was changed, it writes it to a separate `.xmp` file.

The sealed block holds a SHA-256 of each fixed tag, also for tags that are absent. So a changed, added or removed tag is noticed:

- `compare` and `checksum` name it and end with 1
- `lossless` and `lossy` refuse the file, so that the change doesn't get into a new one
- `restore` still works, because it needs only the samples and the sealed copy, and names the tag

This shows mistakes of other programs. It is no signature. The size and position of the tiles may change, because packing again changes them.

### The sealed block

It is in the tag `DNGPrivateData`. The exact format is at the top of [src/sealed.rs](../src/sealed.rs). In short:

- length, SHA-256 and name of the original file, and the checksum of its samples
- a list of cuts: the places in the original whose bytes are not kept
- all other bytes of the original, compressed with zlib
- a SHA-256 of each fixed tag; versions before 0.5.0 neither write nor need them
- a SHA-256 over everything above

| Kind of cut | What `restore` does |
|---|---|
| sensor data | codes the samples again, which gives the original bytes |
| preview | makes a new JPEG of the same size in pixels, padded to the original length so that no other byte moves |
| gone | nothing, the original can't come back |

Version 1 is for lossless files. Version 2 is for lossy files and adds the checksum of the compressed data. A file can have up to
65,535 cuts.

## Layers

| Layer | Answers | Must not know |
|---|---|---|
| **Container** | Where are sensor data, metadata and previews? Which codec, layout and size? | how samples are coded |
| **Layout** | How is a frame split into strips or tiles, and in which order are rows and columns? | the camera or the container |
| **Codec** | Coded bytes to samples and, if possible, samples back to *the same bytes* | where the bytes are in the file |
| **Camera facts** | What does the file not say? Color matrix, white level, crop | anything else; they are tables, not code |

Between reading and writing there is one common form, `Raw`: size, channels, samples, mosaic, linearization table and white level.
Encoding, `compare` and `checksum` see only this.

The container finds the parameters that a codec needs and hands them over. For example, Nikon's coding table is in the MakerNote:
`container/nef.rs` reads it there, and `codec/nikon.rs` only gets the values.

| Part of `src/` | Holds |
|---|---|
| `lib.rs` | what other programs can use, and the order of the layers |
| `main.rs`, `cli/` | the program: arguments, reading and writing files, messages. It uses only what the library offers to everyone |
| `raw.rs` | the common form |
| `read.rs` | from a file to the common form |
| `container/` | the trait `Container`, one file for each maker or format; `tiff_based.rs` and `common.rs` hold what several share |
| `layout.rs` | strips, tiles, interleaving |
| `codec/` | the enum `Codec`: lossless JPEG, Canon's slices, Nikon, Pentax, uncompressed, JPEG XL; `foreign.rs` for formats that a library reads |
| `camera.rs`, `camera/` | what the camera facts mean, and a table for each maker |
| `tiff/` | reader, writer, names of the tags |
| `opcodes.rs` | corrections of the stored values, done before a loss |
| `lossless.rs`, `lossy.rs`, `repack.rs`, `restore.rs`, `compare.rs` | the commands |
| `original.rs` | what `lossless` and `lossy` take from an original besides its sensor data |
| `shrunk.rs` | what a shrunk file says about itself and keeps of its original |
| `output.rs`, `tiles.rs`, `preview.rs`, `sealed.rs` | the parts of a new DNG |
| `fixed.rs` | the tags that must not change |

A file in `src/` uses only layers below its own, never in a circle. The library works on bytes in memory; only the program touches
files and prints.

## Support levels

How far a format is supported follows from its codec and layout:

| Level | Condition | Formats |
|---|---|---|
| **restore** | the codec can give the original bytes again | NEF, DNG, CR2, PEF |
| **one way** | the codec can only read | ORF, RW2, SRW |
| **lossy only** | lossless JPEG XL would hardly be smaller (CR3, compressed RAF), or `restore` can't rebuild the file yet (uncompressed RAF) | CR3, RAF |
| **read** | every frame is decoded exactly, but the camera isn't in the tables | `checksum` and `compare` work |

- `lossless` encodes the original's samples again and refuses the file if that doesn't give the same bytes. One-way formats can't be
  checked like that; their decoders were compared with a second one on sample files.
- A one-way file has cuts of the kind "gone". `lossless` says so when it makes one, and refuses if it wouldn't be smaller than the original.

Not supported yet: files with several raw pictures, and `lossless` for sensor data in several tiles or in several compressed strips.

## The new DNG

### Sensor data without loss

- 16-bit JPEG XL in tiles, each a bare codestream.
- A mosaic is stored as one smooth picture for each position in it: four for Bayer, 36 for a 6x6 mosaic. JPEG XL packs that much
  better. DNG describes it with `RowInterleaveFactor` and `ColumnInterleaveFactor`, which need `DNGBackwardVersion` 1.7.1. Files without
  a mosaic need 1.7.0.
- The samples stay as they were stored, before linearization, black level and crop. The tags for these are copied, or made from what the
  file and the tables say.
- Encoder and decoder are different libraries (`gamut-jxl`, which is libjxl, and `jxl-oxide`), so the check doesn't rely on the
  encoder's own code.
- Normally tiles of 512x512 and effort 5. Larger numbers take longer and don't always give smaller files.
- NEFs that the camera saved in its lossy mode hold positions on a curve. These are kept exactly, and the curve becomes the
  `LinearizationTable`.
- Unused bytes that some cameras leave behind the coded data are kept in the sealed block.

**Packing again:** `lossless` on a file that is already shrunk encodes the samples again, keeps the smaller version of each tile if the
layout is the same, and leaves all other tags as they are.

### Sensor data with loss

`lossy` makes JPEG XL with loss, normally at distance 0.5. Before that:

1. **Scaling to white balance**, only for pictures with three colors per pixel and no black level. Each color is divided by its value in
   `AsShotNeutral`, because JPEG XL works best if equal numbers mean grey. The `WhiteLevel` of each color undoes this.
2. **A square root curve.** Noise grows with the square root of the light, so the loss lies equally far below the noise in dark and in
   bright parts. The `LinearizationTable` undoes this. It has 65,536 entries and takes 131 KB in every file.

The new file is decoded once. Single samples differ, but the averages of areas of 32x32 pixels must not, separately for each color. This
finds wrong places, colors and curves.

**Not for every DNG:** programs apply `OpcodeList1` to the values as they are in the file, before the `LinearizationTable`. In a lossy DNG
these values are on the curve, so a vignetting correction would come out wrong. `lossy` therefore refuses such files. `OpcodeList2` and
`OpcodeList3` come after linearization and are fine.

**Dead pixels** are the exception in `OpcodeList1`. A list of them (`FixBadPixelsList`) names only places and is kept. If they are marked with
an exact value (`FixBadPixelsConstant`), the loss would change the mark, and programs would show black dots. So `lossy` does the correction
itself, before the loss: each marked pixel gets the average of its nearest neighbours of the same color, and the opcode is left out. The colors
come from the file's mosaic, not from the number in the opcode, because files count that number in two different ways. The sealed checksum
is still that of the untouched samples.

`RawDataUniqueID` is left out of lossy files, because it names the original's sensor data.

A lossy file never becomes the input for a second loss. `compare` brings both files to linear values and the same white levels first.

### Preview

One JPEG XL, made from the largest JPEG in the original, in the same size and converted to sRGB: distance 1 in lossless files, 2 in lossy ones.
If the original has no JPEG, the DNG has no preview, and the sensor data is in its first tag list. The DNG specification recommends
a thumbnail there but doesn't require one.

### Metadata

- DNG: the tags of its first list and of the raw image are copied, except those for the size and place of pictures and for checksums of the
  raw data, which no longer fit. Other pictures in the file, such as semantic masks, are not in the new DNG as pictures; their bytes are in
  the sealed block.
- Other formats: the general tags and EXIF are copied, and the DNG tags for color, levels and crop are added. For NEF, serial number and lens
  also become standard tags.
- MakerNotes are kept as the EXIF tag `MakerNote`. If the positions in their tag list count from the start of the file, they are corrected.
  Some models of a brand count this way and others don't; the first position tells which. A MakerNote that a DNG has in `DNGPrivateData`
  is only in the sealed block, and `restore` puts it back.
- Samsung's block behind the sensor data is also written at the end of the new file, where programs look for it.

## Camera facts

The tables in [src/camera](../src/camera) have one line for each model: color matrix, white level if it isn't the largest number, and for each
size of photo which part got light and which part is shown.

- The model's name has to match exactly. A similar name can mean another sensor.
- A model that isn't in a table is refused, because a wrong matrix or crop would give a wrong picture without any message. It would never
  change the sensor data.
- The table's crop is used for the frame sizes it lists, otherwise the one that the file states.
- It is Rust and not a data file, so the compiler and a test check it and no parser is needed.
- Where the numbers come from is at the top of [src/camera.rs](../src/camera.rs) and in the tables; credits are in
  [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

### Converting a matrix

Some cameras store their own matrix `S`, from white-balanced camera colors to linear RGB. Pentax, Olympus and OM System models can use it. It
is converted once for a model, and the result is a normal line in the table:

`ColorMatrix1` = inverse of `A · M · S · G`

| | Meaning |
|---|---|
| `S` | the stored matrix, each row divided by its sum so that grey stays grey |
| `M` | from the matrix's RGB to XYZ: sRGB for Pentax; Olympus and OM System use the color space of the photo, so Adobe RGB is possible |
| `G` | the camera's gains for daylight, on a diagonal |
| `A` | Bradford adaptation from the light that `G` is for to D65 |

## Adding something

- **A camera:** a line in its maker's file in `src/camera/`. Name the source of the matrix, and compare colors, brightness and crop of the
  new DNG with the camera's own JPEG.
- **A codec:** a file in `src/codec/` and a case in `Codec`. It also says which bytes its encoder can give again (`Block::coded`). What
  lies outside stays in the sealed block.
- **A container:** a file in `src/container/` that implements the trait, and a branch in `container::open`.

Two things must not change: the meaning of the checksum, and the way back from files that older versions made.
