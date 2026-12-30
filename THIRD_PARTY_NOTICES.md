# Third-party notices

## nef-compactor

`src/codec/nikon_huffman.rs` is taken from https://github.com/pimlu/nef-compactor (MIT):

Copyright (c) 2026 Stuart Geipel

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## dcraw

Most color matrices, borders and white levels in `src/camera/` are from dcraw 9.28 by Dave Coffin (https://dechifro.org/dcraw/), whose header says about this part: "All
other code remains free for all uses." According to dcraw, the matrices are from Adobe DNG Converter unless noted otherwise.

## rawtoaces-data

Some color matrices in `src/camera/canon.rs` and `src/camera/fujifilm.rs` were calculated from camera sensitivities, surfaces and color matching
functions of rawtoaces-data 1.1.0 (https://github.com/AcademySoftwareFoundation/rawtoaces-data), Academy Software Foundation, Apache-2.0. The
tables mark them. The data themselves are not part of rawshrink.

## Rust crates

Linked into the program, or used while it is built:

| Crate | Licence |
|---|---|
| adler2 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| alloc-no-stdlib 2.0.4 | BSD-3-Clause |
| alloc-stdlib 0.2.4 | BSD-3-Clause |
| block-buffer 0.12.3 | MIT OR Apache-2.0 |
| brotli-decompressor 5.0.3 | BSD-3-Clause/MIT |
| bytemuck 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| cc 1.16.0 | MIT OR Apache-2.0 |
| cfg-if 1.0.5 | MIT OR Apache-2.0 |
| cmake 0.1.58 | MIT OR Apache-2.0 |
| const-oid 0.10.3 | Apache-2.0 OR MIT |
| cpufeatures 0.3.2 | MIT OR Apache-2.0 |
| crc32fast 1.5.6 | MIT OR Apache-2.0 |
| crossbeam-deque 0.8.8 | MIT OR Apache-2.0 |
| crossbeam-epoch 0.9.21 | MIT OR Apache-2.0 |
| crossbeam-utils 0.8.23 | MIT OR Apache-2.0 |
| crypto-common 0.2.2 | MIT OR Apache-2.0 |
| digest 0.11.3 | MIT OR Apache-2.0 |
| either 1.19.0 | MIT OR Apache-2.0 |
| find-msvc-tools 0.1.18 | MIT OR Apache-2.0 |
| flashraw-codecs 0.7.2 | MIT OR Apache-2.0 |
| flashraw-core 0.7.2 | MIT OR Apache-2.0 |
| flate2 1.1.11 | MIT OR Apache-2.0 |
| gamut-codec-abi 1.0.0 | MIT OR Apache-2.0 |
| gamut-color 4.0.0 | MIT OR Apache-2.0 |
| gamut-core 4.0.0 | MIT OR Apache-2.0 |
| gamut-dsp 3.0.0 | MIT OR Apache-2.0 |
| gamut-jxl 1.0.0 | MIT OR Apache-2.0 |
| gamut-jxl-sys 0.2.0 | MIT OR Apache-2.0 |
| hybrid-array 0.4.16 | MIT OR Apache-2.0 |
| jpeg-encoder 0.7.1 | (MIT OR Apache-2.0) AND IJG |
| jpegxl-src 0.12.0 | BSD-3-Clause |
| jxl-bitstream 1.1.0 | MIT OR Apache-2.0 |
| jxl-coding 1.0.1 | MIT OR Apache-2.0 |
| jxl-color 0.11.0 | MIT OR Apache-2.0 |
| jxl-frame 0.13.3 | MIT OR Apache-2.0 |
| jxl-grid 0.6.2 | MIT OR Apache-2.0 |
| jxl-image 0.13.0 | MIT OR Apache-2.0 |
| jxl-jbr 0.2.1 | MIT OR Apache-2.0 |
| jxl-modular 0.11.3 | MIT OR Apache-2.0 |
| jxl-oxide 0.12.6 | MIT OR Apache-2.0 |
| jxl-oxide-common 1.0.0 | MIT OR Apache-2.0 |
| jxl-render 0.12.4 | MIT OR Apache-2.0 |
| jxl-threadpool 1.0.0 | MIT OR Apache-2.0 |
| jxl-vardct 0.11.1 | MIT OR Apache-2.0 |
| libc 0.2.192 | MIT OR Apache-2.0 |
| miniz_oxide 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| pin-project-lite 0.2.19 | Apache-2.0 OR MIT |
| proc-macro2 1.0.112 | MIT OR Apache-2.0 |
| quote 1.0.47 | MIT OR Apache-2.0 |
| rayon 1.12.0 | MIT OR Apache-2.0 |
| rayon-core 1.13.0 | MIT OR Apache-2.0 |
| sha2 0.11.3 | MIT OR Apache-2.0 |
| shlex 2.0.1 | MIT OR Apache-2.0 |
| simd-adler32 0.3.10 | MIT |
| syn 3.0.10 | MIT OR Apache-2.0 |
| thiserror 2.0.24 | MIT OR Apache-2.0 |
| thiserror-impl 2.0.24 | MIT OR Apache-2.0 |
| tracing 0.1.45 | MIT |
| tracing-core 0.1.37 | MIT |
| typenum 1.20.1 | MIT OR Apache-2.0 |
| unicode-ident 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| zlib-rs 0.6.10 | Zlib |
| zune-core 0.4.12 | MIT OR Apache-2.0 OR Zlib |
| zune-core 0.5.6 | MIT OR Apache-2.0 OR Zlib |
| zune-inflate 0.2.56 | MIT OR Apache-2.0 OR Zlib |
| zune-jpeg 0.4.21 | MIT OR Apache-2.0 OR Zlib |
| zune-jpeg 0.5.19 | MIT OR Apache-2.0 OR Zlib |

`jpegxl-src` only runs while the program is built. It is published under BSD-3-Clause; one of its source files still
carries an older GPL notice.

`jpeg-encoder`: this software is based in part on the work of the Independent JPEG Group.

## libjxl

Built from the source in `jpegxl-src` and linked statically.

```text
Copyright (c) the JPEG XL Project Authors.
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## highway

Built from the source in `jpegxl-src` and linked statically.

```text
Copyright (c) The Highway Project Authors. All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1.  Redistributions of source code must retain the above copyright notice, this
    list of conditions and the following disclaimer.

2.  Redistributions in binary form must reproduce the above copyright notice,
    this list of conditions and the following disclaimer in the documentation
    and/or other materials provided with the distribution.

3.  Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## brotli

Built from the source in `jpegxl-src` and linked statically.

```text
Copyright (c) 2009, 2010, 2013-2016 by the Brotli Authors.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## skcms

Built from the source in `jpegxl-src` and linked statically.

```text
// Copyright (c) 2018 Google Inc. All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are
// met:
//
//    * Redistributions of source code must retain the above copyright
// notice, this list of conditions and the following disclaimer.
//    * Redistributions in binary form must reproduce the above
// copyright notice, this list of conditions and the following disclaimer
// in the documentation and/or other materials provided with the
// distribution.
//    * Neither the name of Google Inc. nor the names of its
// contributors may be used to endorse or promote products derived from
// this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
// "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
// LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
// OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
// LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
// DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
// THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

--------------------------------------------------------------------------------
```
