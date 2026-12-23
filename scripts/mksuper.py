#!/usr/bin/env python3
"""mksuper.py OUTDIR: build a sparse super.img (system/system_ext/product/vendor) from the AOSP out dir into OUTDIR (stdlib Python)."""
import hashlib, subprocess, sys
from pathlib import Path
A = Path("/var/home/kapil/projects/bitra/android/roms/lineageos/a17")
OUT = A/"out/target/product/bitra-mainline"; BIN = A/"out/host/linux-x86/bin"
DEST = Path(sys.argv[1]); DEST.mkdir(parents=True, exist_ok=True)
SUPER, GROUP = 10200547328, 10196353024
cmd = [str(BIN/"lpmake"), "--metadata-size", "65536", "--super-name", "super", "--metadata-slots", "2",
       "--device", f"super:{SUPER}", "--group", f"bitra_dynamic_partitions:{GROUP}", "--sparse", "--output", str(DEST/"super.img")]
raw = DEST/"raw"; raw.mkdir(exist_ok=True)
for p in ("system", "system_ext", "product", "vendor"):
    src = OUT/f"{p}.img"
    if src.read_bytes()[:4] == bytes.fromhex("3aff26ed"):
        r = raw/f"{p}.img"; subprocess.run([str(BIN/"simg2img"), str(src), str(r)], check=True); src = r
    cmd += ["--partition", f"{p}:readonly:{src.stat().st_size}:bitra_dynamic_partitions", "--image", f"{p}={src}"]
subprocess.run(cmd, check=True)
for f in raw.iterdir(): f.unlink()
raw.rmdir()
h = hashlib.sha256()
with open(DEST/"super.img", "rb") as f:
    for b in iter(lambda: f.read(1 << 22), b""): h.update(b)
(DEST/"super.img.sha256").write_text(h.hexdigest() + "  super.img\n")
print(h.hexdigest(), DEST/"super.img")
