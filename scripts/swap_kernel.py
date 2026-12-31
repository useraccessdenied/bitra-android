#!/usr/bin/env python3
"""swap_kernel.py REF.img Image.gz OUT.img : REF with only the kernel replaced (ramdisk, dtb, cmdline kept)."""
import runpy, sys
from pathlib import Path

src = (Path(__file__).resolve().parent.parent / "stride/install/make_boot.py").read_text()
m = {"__file__": str(Path(__file__).resolve().parent.parent / "stride/install/make_boot.py")}
exec(src.rsplit("\nmain()", 1)[0], m)
ref, kernel, out = sys.argv[1], Path(sys.argv[2]).read_bytes(), Path(sys.argv[3])
h = m["parse"](ref)
m["gunzip_kernel"](kernel)
h.update(kernel=kernel, ksize=len(kernel))
img = m["assemble"](h, h["ramdisk"], h["cmdline"])
assert len(img) <= m["BOOT_SIZE"]
out.write_bytes(img)
got = m["parse"](out)
assert got["kernel"] == kernel and got["ramdisk"] == h["ramdisk"] and got["dtb"] == h["dtb"] and m["image_id"](got) == got["id"]
print(out, len(img), m["sha"](img))
