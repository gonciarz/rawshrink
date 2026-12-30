#!/usr/bin/env python3
"""Make the source archive, the ebuild and its Manifest from the working tree.

python3 -I dist/gentoo/package.py FOLDER    writes FOLDER/rawshrink-VERSION.tar.gz
Attach the archive to the GitHub release vVERSION, where the ebuild downloads it. To install without a release,
copy it to /var/cache/distfiles. Needs `cargo fetch` before.
"""
import gzip, hashlib, io, re, sys, tarfile, tomllib
from pathlib import Path

root = Path(__file__).resolve().parents[2]
pkg = root / "dist/gentoo/media-gfx/rawshrink"
version = tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
name = f"rawshrink-{version}"
PUBLIC = ["Cargo.toml", "Cargo.lock", "COPYING", "README.md", "THIRD_PARTY_NOTICES.md", "docs/CHECKSUM.md",
          "docs/design.md"]
files = sorted(PUBLIC + [str(p.relative_to(root)) for p in (root / "src").rglob("*.rs")])

# Same content gives the same archive: no dates, no owner
buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tar:
    for f in files:
        data = (root / f).read_bytes()
        info = tarfile.TarInfo(f"{name}/{f}")
        info.size, info.mode = len(data), 0o644
        tar.addfile(info, io.BytesIO(data))
archive = gzip.compress(buf.getvalue(), 9, mtime=0)
(Path(sys.argv[1]) / f"{name}.tar.gz").write_bytes(archive)


def dist(file, data):
    b2, s5 = hashlib.blake2b(data).hexdigest(), hashlib.sha512(data).hexdigest()
    return f"DIST {file} {len(data)} BLAKE2B {b2} SHA512 {s5}\n"


lines, crates = [dist(f"{name}.tar.gz", archive)], []
cache = next((Path.home() / ".cargo/registry/cache").glob("index.crates.io-*"))
for c in tomllib.loads((root / "Cargo.lock").read_text())["package"]:
    if "source" not in c:
        continue
    file = f"{c['name']}-{c['version']}.crate"
    data = (cache / file).read_bytes()
    if hashlib.sha256(data).hexdigest() != c["checksum"]:
        sys.exit(f"{file} does not match Cargo.lock")
    lines.append(dist(file, data))
    crates.append(f"\t{c['name']}@{c['version']}\n")
(pkg / "Manifest").write_text("".join(sorted(lines)))
ebuild = pkg / f"{name}.ebuild"
for old in pkg.glob("*.ebuild"):
    text = old.read_text()
    old.rename(ebuild)
ebuild.write_text(re.sub(r'CRATES="\n.*?"', lambda _: 'CRATES="\n' + "".join(crates) + '"', text, flags=re.S))
print(name, len(files), "files,", len(crates), "crates")
