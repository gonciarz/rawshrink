# The checksum, and how to prove a file is lossless

## Definition

SHA-256 over all sensor samples as they are stored in the file:

- the full stored frame, including masked borders, before any crop
- before linearization table, black level, white balance or demosaicing
- row by row, left to right; with several channels, R G B of each pixel together
- each sample as an unsigned 16-bit little-endian number, nothing in between

A NEF saved in the camera's lossy mode is covered the same way: the checksum is
over the rounded values as stored, not over what the sensor saw. A stored value
below 0 (a few files have them) counts modulo 65536, so -1 is 65535.

Tiles, JPEG XL row and column interleaving, compression and byte order of the
file have no influence. Previews and metadata are not covered.

`rawshrink checksum --dump FILE | sha256sum` gives the same value, so the
checksum needs no trust in rawshrink's hashing.

## What proves what

1. **The original was decoded correctly.** `checksum --prove` codes the samples
   again as the file does, for example with its own Huffman tables, and compares
   the result with the bytes in the file. If they are equal, no information was
   lost in decoding. Works for Nikon lossless, Nikon lossy, Canon CR2, Pentax
   PEF, lossless JPEG and uncompressed data.
   Some Nikons leave unused bits and bytes behind the coded data; they hold no
   samples and are not part of this comparison.
2. **The samples have the right meaning.** Step 1 alone would not notice a
   decoder that is wrong in a reversible way (swapped columns, for example).
   For this the samples were compared with those of LibRaw, a separate decoder.
3. **The copy equals the original.** `compare` decodes both files and compares
   every sample directly. It does not rely on checksums. It also compares the
   mosaic pattern and the linearization table, which give the samples meaning.

JPEG XL has many encodings of the same picture, so step 1 is not possible for
it; step 3 takes its place.

## Lossy files

This is about lossy JPEG XL, not about NEFs that the camera rounded.

Their samples differ from the original by design. `checksum` marks them LOSSY;
the value may depend on the version of the JPEG XL decoder.

So lossy files have a second checksum, shown by `checksum` as `compressed`:

- SHA-256 over the compressed bytes of all JPEG XL tiles, one after another, in the order of `TileOffsets`
- no decoder is involved, so the value is the same with every version
- `lossy` stores it in the file. `checksum` calculates it again, says `unchanged` or `CHANGED`, and ends with 1 if it changed.
  If the damage makes a tile unreadable, it ends with an error (2) instead.
- not covered: previews, metadata, and the tags that describe the samples, such as the linearization table; those have
  checksums of their own, see below

`original` is the first checksum of the file the lossy one was made from. It tells which photo that was
(`rawshrink checksum photo.nef` gives the same value), not that nothing was lost.

Lossy files from rawshrink 0.3.0 and older have neither; `checksum` then only shows the value of the compressed data.

## Tags that give the samples meaning

Since 0.5.0, lossless and lossy files also hold a SHA-256 of each tag that says what the samples mean, such as mosaic,
linearization table, black and white level. `checksum` and `compare` name the tags another program changed and end with 1,
even if all samples are equal. They say nothing about files from older versions. The list: [src/fixed.rs](../src/fixed.rs).

All checksums here show damage and accidental changes. They are not a signature: whoever changes the file on purpose can replace them too.
