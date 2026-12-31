#!/usr/bin/env python3
"""make_boot.py: assemble (never flash) the permanent Android boot image for bitra.

Kernel, DTB blob, load addresses and page size are taken byte for byte from the reference image that is known to
RAM-boot (android-t12.img). Only two things change: the ramdisk becomes Android's own (no NCM wrapper) and the
command line is de-duplicated and stripped of debug arguments.

  make_boot.py inspect IMG...
  make_boot.py build [--reference IMG] [--ramdisk FILE | --rom-boot IMG] [--fstab FILE] [--safetynet SECONDS]
                     [--quiet] --out NEW.img

Stdlib only. Refuses to overwrite its output, and re-parses what it wrote.
"""
import argparse, gzip, hashlib, json, struct, sys, zlib
from pathlib import Path

A = Path(__file__).resolve().parents[1]
REF = A / "releases/a17-ncm-debug/android-t15.img"
OUT = A / "roms/lineageos/a17/out/target/product/bitra-mainline"
BOOT_SIZE = 100663296
HDR = struct.Struct("<8s10I16s512s32s1024sIQIIQ")   # AOSP boot_img_hdr_v2, 1660 bytes
LZ4_LEGACY = bytes.fromhex("02214c18")
FSTABS = ("system/etc/fstab.bitra", "system/fstab.bitra")

# Arguments the kernel and first-stage init need; the image is refused without them.
REQUIRED = ["androidboot.hardware=bitra", "androidboot.boot_devices=soc@0/1d84000.ufshc",
            "firmware_class.path=/vendor/firmware", "panic=5"]
# Serial console arguments: nothing is attached to the UART on a permanent install.
DEBUG_KEYS = {"console", "earlycon", "androidboot.console"}


def die(msg):
    sys.exit("make_boot: " + msg)


def sha(b):
    return hashlib.sha256(b).hexdigest()


def up(n, page):
    return (n + page - 1) // page * page


def parse(path):
    d = Path(path).read_bytes()
    if len(d) < HDR.size or d[:8] != b"ANDROID!":
        die(f"{path}: not an Android boot image")
    f = HDR.unpack_from(d)
    h = dict(zip(("ksize", "kaddr", "rsize", "raddr", "ssize", "saddr", "tags", "page", "version", "os"), f[1:11]))
    h.update(name=f[11], id=f[13], cmdline=(f[12].rstrip(b"\0") + f[14].rstrip(b"\0")).decode(),
             dtbo_size=f[15], hsize=f[17], dsize=f[18], daddr=f[19])
    if h["version"] != 2 or h["hsize"] != HDR.size:
        die(f"{path}: header v{h['version']} size {h['hsize']}, need v2 / {HDR.size}")
    if h["ssize"] or h["dtbo_size"]:
        die(f"{path}: unexpected second stage or recovery dtbo")
    page, pos = h["page"], h["page"]
    for key, size in (("kernel", h["ksize"]), ("ramdisk", h["rsize"]), ("dtb", h["dsize"])):
        h[key] = d[pos:pos + size]
        if len(h[key]) != size:
            die(f"{path}: truncated {key}")
        pos += up(size, page)
    h["used"] = pos
    return h


def image_id(h):
    """mkbootimg's v2 id: sha1 over each section followed by its little-endian size."""
    s = hashlib.sha1()
    for blob in (h["kernel"], h["ramdisk"], b"", b"", h["dtb"]):   # b"": second stage, recovery dtbo
        s.update(blob)
        s.update(struct.pack("<I", len(blob)))
    return s.digest().ljust(32, b"\0")


def gunzip_kernel(k):
    """Return (Image, bytes appended after the gzip stream)."""
    if k[:2] != b"\x1f\x8b":
        die("kernel is not gzip; the bootloader needs Image.gz (docs/46)")
    z = zlib.decompressobj(31)
    image = z.decompress(k) + z.flush()
    if not z.eof or image[56:60] != b"ARM\x64":
        die("kernel is not a complete gzip-compressed arm64 Image")
    return image, z.unused_data


def fdts(blob):
    """Offsets and sizes of the flattened device trees in a blob."""
    res, pos = [], blob.find(b"\xd0\x0d\xfe\xed")
    while pos >= 0:
        size = struct.unpack_from(">I", blob, pos + 4)[0] if pos + 8 <= len(blob) else 0
        if 40 <= size <= len(blob) - pos:
            res.append((pos, size))
            pos = blob.find(b"\xd0\x0d\xfe\xed", pos + size)
        else:
            pos = blob.find(b"\xd0\x0d\xfe\xed", pos + 4)
    return res


def lz4_block(src):
    out, i = bytearray(), 0
    while i < len(src):
        token = src[i]; i += 1
        n = token >> 4
        if n == 15:
            while True:
                b = src[i]; i += 1; n += b
                if b != 255: break
        out += src[i:i + n]; i += n
        if i >= len(src):
            break
        off = src[i] | src[i + 1] << 8; i += 2
        n = (token & 15) + 4
        if n == 19:
            while True:
                b = src[i]; i += 1; n += b
                if b != 255: break
        start = len(out) - off
        if off == 0 or start < 0:
            die("corrupt lz4 ramdisk")
        while n > 0:
            piece = out[start:start + min(n, off)]
            out += piece; n -= len(piece); start += len(piece)
    return bytes(out)


def unpack_ramdisk(r):
    if r[:4] == LZ4_LEGACY:
        out, i = bytearray(), 4
        while i + 4 <= len(r):
            n = struct.unpack_from("<I", r, i)[0]; i += 4
            if n == 0x184C2102: continue
            if n == 0: break
            if i + n > len(r): die("truncated lz4 ramdisk")
            out += lz4_block(r[i:i + n]); i += n
        return bytes(out)
    if r[:2] == b"\x1f\x8b":
        return gzip.decompress(r)
    if r[:6] == b"070701":
        return r
    die(f"unknown ramdisk compression {r[:4].hex()}")


def cpio_read(c):
    items, i = [], 0
    while True:
        if c[i:i + 6] not in (b"070701", b"070702"):
            die(f"bad cpio magic at {i}")
        f = [int(c[i + 6 + 8 * k:i + 14 + 8 * k], 16) for k in range(13)]
        nlen, size = f[11], f[6]
        name = c[i + 110:i + 110 + nlen - 1].decode()
        start = up(i + 110 + nlen, 4)
        if name == "TRAILER!!!":
            return items
        items.append((name, f, c[start:start + size]))
        i = up(start + size, 4)


def cpio_write(items):
    out = bytearray()
    trailer = ("TRAILER!!!", [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0], b"")
    for name, f, data in [*items, trailer]:
        f = list(f); raw = name.encode() + b"\0"
        f[6], f[11], f[12] = len(data), len(raw), 0
        out += b"070701" + b"".join(b"%08x" % v for v in f) + raw
        out += b"\0" * (-len(out) % 4) + data
        out += b"\0" * (-len(out) % 4)
    return bytes(out)


def data_line(text):
    lines = [l.split() for l in text.splitlines() if l.strip() and not l.lstrip().startswith("#")]
    found = [l for l in lines if len(l) >= 5 and l[1] == "/data"]
    if len(found) != 1:
        die(f"fstab has {len(found)} /data lines, need exactly 1")
    return found[0]


def check_ramdisk(items):
    files = {n.removeprefix("./").lstrip("/"): (f, d) for n, f, d in items}
    init = files.get("init")
    if not init or init[1][:4] != b"\x7fELF" or not init[0][1] & 0o111:
        die("/init is missing, not executable or not an ELF (is this the debug wrapper?)")
    bad = [n for n in files if "busybox" in n or n in ("force_debuggable", "adb_debug.prop")]
    if bad:
        die(f"debug files in the ramdisk: {bad}")
    found = [n for n in FSTABS if n in files]
    if not found:
        die(f"{FSTABS} are missing from the ramdisk")
    return data_line(files[found[0]][1].decode())


def make_cmdline(ref, safetynet, quiet):
    out = []
    for a in ref.split():
        key = a.split("=", 1)[0]
        if key in DEBUG_KEYS or a in out or key == "androidboot.bitra_safetynet":
            continue
        if quiet and key == "loglevel":
            a = "loglevel=4"
        out.append(a)
    missing = [a for a in REQUIRED if a not in out]
    if missing:
        die(f"reference command line lacks {missing}")
    if safetynet:
        out.append(f"androidboot.bitra_safetynet={safetynet}")
    line = " ".join(out)
    if len(line.encode()) > 511:
        die("command line does not fit the 512-byte header field")
    return line


def assemble(ref, ramdisk, cmdline):
    h = dict(ref, ramdisk=ramdisk, rsize=len(ramdisk))
    head = HDR.pack(b"ANDROID!", h["ksize"], h["kaddr"], h["rsize"], h["raddr"], 0, h["saddr"], h["tags"], h["page"],
                    2, h["os"], h["name"], cmdline.encode(), image_id(h), b"", 0, 0, HDR.size, h["dsize"], h["daddr"])
    out = bytearray()
    for b in (head, h["kernel"], ramdisk, h["dtb"]):
        out += b + b"\0" * (-len(b) % h["page"])
    return bytes(out)


def describe(path):
    h = parse(path)
    image, tail = gunzip_kernel(h["kernel"]) if h["kernel"][:2] == b"\x1f\x8b" else (h["kernel"], b"")
    info = {"file": str(path), "used_bytes": h["used"], "page": h["page"], "os_version": hex(h["os"]),
            "addr": {k: hex(h[k]) for k in ("kaddr", "raddr", "saddr", "tags", "daddr")},
            "id_matches": image_id(h) == h["id"],
            "kernel": {"size": h["ksize"], "gzip": h["kernel"][:2] == b"\x1f\x8b", "sha256": sha(h["kernel"]),
                       "image_size": len(image), "image_sha256": sha(image), "appended": len(tail),
                       "appended_fdts": fdts(tail)},
            "dtb": {"size": h["dsize"], "sha256": sha(h["dtb"]), "fdts": fdts(h["dtb"])},
            "ramdisk": {"size": h["rsize"], "sha256": sha(h["ramdisk"]), "magic": h["ramdisk"][:4].hex()},
            "cmdline": h["cmdline"]}
    try:
        info["ramdisk"]["files"] = [n for n, _, _ in cpio_read(unpack_ramdisk(h["ramdisk"]))][:60]
    except (SystemExit, IndexError, ValueError) as e:
        info["ramdisk"]["files"] = f"unreadable: {e}"
    print(json.dumps(info, indent=1))


def build(a):
    out = Path(a.out)
    if out.exists():
        die(f"{out} exists; choose a new name")
    if a.safetynet and not 300 <= a.safetynet <= 3600:
        die("--safetynet must be 0 or 300..3600 seconds")
    ref = parse(a.reference)
    gunzip_kernel(ref["kernel"])
    if not fdts(ref["dtb"]):
        die("reference DTB section holds no device tree")
    packed = Path(a.ramdisk).read_bytes() if a.ramdisk else parse(a.rom_boot)["ramdisk"]
    items = cpio_read(unpack_ramdisk(packed))
    if a.fstab:
        new = Path(a.fstab).read_bytes()
        if not any(n in FSTABS for n, _, _ in items):
            die(f"{FSTABS} are not in the ramdisk, nothing to replace")
        items = [(n, f, new if n in FSTABS else d) for n, f, d in items]
        packed = gzip.compress(cpio_write(items), 9, mtime=0)
        items = cpio_read(unpack_ramdisk(packed))
    # First-stage init reads /fstab.<suffix>; the ROM ramdisk only has system/fstab.bitra, which it never looks at.
    if not any(n == "fstab.bitra" for n, _, _ in items):
        src = next(((f, d) for n, f, d in items if n in FSTABS), None)
        if src:
            top = list(src[0]); top[0] = 0x7ffffff0
            items.append(("fstab.bitra", top, src[1]))
            packed = gzip.compress(cpio_write(items), 9, mtime=0)
            items = cpio_read(unpack_ramdisk(packed))
    data = check_ramdisk(items)
    if data[2] != "f2fs" or "formattable" not in data[4].split(","):
        die(f"/data is '{' '.join(data)}': need f2fs + formattable (pass --fstab fstab.bitra.production)")
    cmdline = make_cmdline(ref["cmdline"], a.safetynet, a.quiet)
    img = assemble(ref, packed, cmdline)
    if len(img) > BOOT_SIZE:
        die("image is larger than the boot partition")
    out.parent.mkdir(parents=True, exist_ok=True)
    with open(out, "xb") as f:
        f.write(img)
    chk = parse(out)
    same = all(chk[k] == ref[k] for k in ("kernel", "dtb", "kaddr", "raddr", "saddr", "tags", "daddr", "page", "os"))
    if not (same and chk["ramdisk"] == packed and chk["cmdline"] == cmdline and image_id(chk) == chk["id"]
            and chk["used"] == len(img)):
        die(f"{out} failed its re-parse; do not use it")
    man = {"image": out.name, "size": len(img), "sha256": sha(img),
           "partition_sha256_if_zero_padded": sha(img + b"\0" * (BOOT_SIZE - len(img))),
           "reference": str(a.reference), "kernel_sha256": sha(chk["kernel"]), "dtb_sha256": sha(chk["dtb"]),
           "ramdisk_sha256": sha(packed), "data_fstab": " ".join(data), "safetynet_seconds": a.safetynet,
           "cmdline": cmdline}
    Path(str(out) + ".json").write_text(json.dumps(man, indent=1) + "\n")
    print(json.dumps(man, indent=1))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("inspect"); p.add_argument("images", nargs="+")
    p = sub.add_parser("build")
    p.add_argument("--reference", default=REF)
    g = p.add_mutually_exclusive_group()
    g.add_argument("--ramdisk"); g.add_argument("--rom-boot", default=OUT / "boot.img")
    p.add_argument("--fstab", help="replace system/etc/fstab.bitra inside the ramdisk")
    p.add_argument("--safetynet", type=int, default=0, help="seconds until reboot to bootloader (0 = off)")
    p.add_argument("--quiet", action="store_true", help="loglevel=4 instead of 7")
    p.add_argument("--out", required=True)
    a = ap.parse_args()
    if a.cmd == "inspect":
        for i in a.images: describe(i)
    else:
        build(a)


main()
