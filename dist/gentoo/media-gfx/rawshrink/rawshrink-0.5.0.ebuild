# Copyright 2026
# Distributed under the terms of the GNU General Public License v3, like rawshrink itself

# CRATES and Manifest are written by dist/gentoo/package.py, which also makes the source archive.
EAPI=8

CRATES="
	adler2@2.0.1
	alloc-no-stdlib@2.0.4
	alloc-stdlib@0.2.4
	block-buffer@0.12.3
	brotli-decompressor@5.0.3
	bytemuck@1.25.2
	cc@1.16.0
	cfg-if@1.0.5
	cmake@0.1.58
	const-oid@0.10.3
	cpufeatures@0.3.2
	crc32fast@1.5.6
	crossbeam-deque@0.8.8
	crossbeam-epoch@0.9.21
	crossbeam-utils@0.8.23
	crypto-common@0.2.2
	digest@0.11.3
	either@1.19.0
	find-msvc-tools@0.1.18
	flashraw-codecs@0.7.2
	flashraw-core@0.7.2
	flate2@1.1.11
	gamut-codec-abi@1.0.0
	gamut-color@4.0.0
	gamut-core@4.0.0
	gamut-dsp@3.0.0
	gamut-jxl@1.0.0
	gamut-jxl-sys@0.2.0
	hybrid-array@0.4.16
	jpeg-encoder@0.7.1
	jpegxl-src@0.12.0
	jxl-bitstream@1.1.0
	jxl-coding@1.0.1
	jxl-color@0.11.0
	jxl-frame@0.13.3
	jxl-grid@0.6.2
	jxl-image@0.13.0
	jxl-jbr@0.2.1
	jxl-modular@0.11.3
	jxl-oxide@0.12.6
	jxl-oxide-common@1.0.0
	jxl-render@0.12.4
	jxl-threadpool@1.0.0
	jxl-vardct@0.11.1
	libc@0.2.192
	miniz_oxide@0.9.1
	pin-project-lite@0.2.19
	proc-macro2@1.0.112
	quote@1.0.47
	rayon@1.12.0
	rayon-core@1.13.0
	sha2@0.11.3
	shlex@2.0.1
	simd-adler32@0.3.10
	syn@3.0.10
	thiserror@2.0.24
	thiserror-impl@2.0.24
	tracing@0.1.45
	tracing-core@0.1.37
	typenum@1.20.1
	unicode-ident@1.0.27
	zlib-rs@0.6.10
	zune-core@0.4.12
	zune-core@0.5.6
	zune-inflate@0.2.56
	zune-jpeg@0.4.21
	zune-jpeg@0.5.19
"
RUST_MIN_VER="1.92.0"

inherit cargo

DESCRIPTION="Repacks NEF and DNG raw files as DNG 1.7.1 with JPEG XL, provably lossless"
HOMEPAGE="https://github.com/gonciarz/rawshrink"
SRC_URI="
	https://github.com/gonciarz/rawshrink/releases/download/v${PV}/${P}.tar.gz
	${CARGO_CRATE_URIS}
"

LICENSE="GPL-3"
# Dependent crate licenses, with libjxl, highway, brotli and skcms from jpegxl-src
LICENSE+=" Apache-2.0 BSD IJG MIT Unicode-3.0 ZLIB"
SLOT="0"
KEYWORDS="~amd64 ~arm64"
# The source archive is made by package.py and attached to the release; GitHub's own archives have other checksums
RESTRICT="mirror"

# jpegxl-src builds its own libjxl and links it statically
BDEPEND="dev-build/cmake"

DOCS=( README.md THIRD_PARTY_NOTICES.md docs/CHECKSUM.md docs/design.md )

src_install() {
	dobin "$(cargo_target_dir)/rawshrink"
	einstalldocs
}
