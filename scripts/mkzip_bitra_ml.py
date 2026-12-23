#!/usr/bin/env python3
"""Build the flashable package for the bitra-mainline Android 17 ROM from the AOSP out dir.
Creates super.img (lpmake, sparse) from system/system_ext/product/vendor, and a zip with
  boot.img, super.img, SHA256SUMS, flash-fastboot.py (host, fastboot), META-INF/.../update-binary (recovery, dd + readback).
Writes only the `boot` and `super` partitions (project rule: never firmware LUNs). Stdlib only."""
import hashlib, os, subprocess, sys, zipfile
from pathlib import Path
A = Path("/var/home/kapil/projects/bitra/android/roms/lineageos/a17")
OUT = A/"out/target/product/bitra-mainline"; BIN = A/"out/host/linux-x86/bin"
DEST = Path("/var/home/kapil/projects/bitra/android/releases/a17-mainline"); DEST.mkdir(parents=True, exist_ok=True)
SUPER = 10200547328; GROUP = 10196353024
parts = ["system", "system_ext", "product", "vendor"]
cmd = [str(BIN/"lpmake"), "--metadata-size", "65536", "--super-name", "super", "--metadata-slots", "2",
       "--device", f"super:{SUPER}", "--group", f"bitra_dynamic_partitions:{GROUP}", "--sparse", "--output", str(DEST/"super.img")]
TMP = DEST/"raw"; TMP.mkdir(exist_ok=True)
for p in parts:
    src = OUT/f"{p}.img"
    if src.read_bytes()[:4] == bytes.fromhex("3aff26ed"):  # Android sparse magic
        raw = TMP/f"{p}.img"; subprocess.run([str(BIN/"simg2img"), str(src), str(raw)], check=True); src = raw
    sz = src.stat().st_size
    cmd += ["--partition", f"{p}:readonly:{sz}:bitra_dynamic_partitions", "--image", f"{p}={src}"]
subprocess.run(cmd, check=True)
(DEST/"boot.img").write_bytes((OUT/"boot.img").read_bytes())
def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""): h.update(b)
    return h.hexdigest()
sums = {n: sha(DEST/n) for n in ("boot.img", "super.img")}
(DEST/"SHA256SUMS").write_text("".join(f"{v}  {k}\n" for k, v in sums.items()))
UPDATER = r'''#!/sbin/sh
# bitra-mainline Android 17: writes boot + super only, verifies by readback.
OUTFD=/proc/self/fd/$2; ZIP="$3"
ui() { echo "ui_print $1" > $OUTFD; echo "ui_print" > $OUTFD; }
set -e
T=/tmp/bitra-install; mkdir -p $T; cd $T
unzip -o "$ZIP" boot.img super.img SHA256SUMS -d $T >/dev/null
ui "Verifying package"; sha256sum -c SHA256SUMS
BOOT=/dev/block/by-name/boot; SUP=/dev/block/by-name/super
ui "Writing boot"; dd if=boot.img of=$BOOT bs=1M conv=fsync
SZ=$(stat -c %s boot.img); H=$(sha256sum boot.img | cut -d' ' -f1); R=$(head -c $SZ $BOOT | sha256sum | cut -d' ' -f1)
[ "$H" = "$R" ] || { ui "boot readback mismatch"; exit 1; }
ui "Writing super (this takes minutes)"
simg2img super.img $SUP || { ui "simg2img failed"; exit 1; }
sync; ui "Done. Wipe /data (format) before first boot."
exit 0
'''
FASTBOOT = '''#!/usr/bin/env python3
"""Host-side flash of the bitra-mainline Android 17 package (fastboot). Run only after the owner's go."""
import subprocess, sys
for a in (["flash", "boot", "boot.img"], ["flash", "super", "super.img"]):
    subprocess.run(["fastboot", *a], check=True)
print("done: boot + super flashed; format userdata (fastboot erase userdata or recovery) before first boot")
'''
zipname = DEST/"lineage-24.0-bitra-mainline-6.18-UNTESTED.zip"
with zipfile.ZipFile(zipname, "w", zipfile.ZIP_STORED) as z:
    for n in ("boot.img", "super.img", "SHA256SUMS"): z.write(DEST/n, n)
    z.writestr("flash-fastboot.py", FASTBOOT)
    zi = zipfile.ZipInfo("META-INF/com/google/android/update-binary"); zi.external_attr = 0o755 << 16
    z.writestr(zi, UPDATER)
    z.writestr("META-INF/com/google/android/updater-script", "# #MAGIC# (script mode: update-binary does the work)\n")
(DEST/"lineage-24.0-bitra-mainline-6.18-UNTESTED.zip.sha256").write_text(f"{sha(zipname)}  {zipname.name}\n")
print(zipname, zipname.stat().st_size, sha(zipname))
