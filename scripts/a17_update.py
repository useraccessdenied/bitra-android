#!/usr/bin/env python3
"""a17_update.py : put the built system/system_ext/product/vendor images on the installed phone (userdata is kept).

Phone in Android (adb) -> RAM-boot the rescue system -> write the changed blocks of `super` -> verify every partition
extent and the metadata by sha256 -> reboot into the installed Android.  releases/super-on-phone.raw records the result.
A run cut short while writing is finished with --resume (same images, every block rewritten from the old state).
"""
import hashlib, re, subprocess, sys, time
from pathlib import Path

A = Path(__file__).resolve().parent.parent
STATE, NEW = A / "releases/super-on-phone.raw", A / "releases/super-new.raw"
HOST = A / "roms/lineageos/a17/out/host/linux-x86/bin"


def run(*cmd, **kw):
    return subprocess.run([str(c) for c in cmd], check=True, **kw)


def agent(args, stdin=None, timeout=900):
    out = subprocess.run(["ssh", "mac", "bitra-agent " + args], stdin=stdin, capture_output=True, timeout=timeout).stdout.decode(errors="replace")
    print("$", args.split()[0], "->", " ".join(out.split())[:160], flush=True)
    return out


def wait(what, args, want, tries=40, pause=6):
    for _ in range(tries):
        time.sleep(pause)
        if want in agent(args):
            return
    sys.exit("timeout waiting for " + what)


def extents(raw):
    """(name, first 4 KiB block, blocks) of everything the ROM reads from super."""
    out = run(HOST / "lpdump", raw, capture_output=True, text=True).stdout
    ext, name = [("metadata", 1, 255)], None
    for line in out.splitlines():
        if line.startswith("  Name: "):
            name = line.split()[1]
        m = re.match(r"\s+(\d+) \.\. (\d+) linear super (\d+)", line)
        if m and name:
            lo, hi, start = map(int, m.groups())
            n = hi - lo + 1
            assert start % 8 == 0 and n % 8 == 0, (name, start, n)
            ext.append((name, start // 8, n // 8))
    assert len(ext) == 5, ext
    return ext


def stale(state, new):
    """STATE, with every block that NEW claims and STATE did not made to differ, so that it gets written.

    Outside STATE's partitions the phone holds old leftovers, not the zeros of the image file.
    """
    have = [(start, start + n) for _, start, n in extents(state)]
    copy = state.with_name("super-diff-base.raw")
    run("cp", "--reflink=auto", state, copy)
    with open(copy, "r+b") as f, open(new, "rb") as src:
        for _, start, n in extents(new):
            for b in range(start, start + n):
                if not any(lo <= b < hi for lo, hi in have):
                    src.seek(b * 4096)
                    data = src.read(4096)
                    f.seek(b * 4096)
                    f.write(bytes([data[0] ^ 0xff]) + data[1:])
    return copy


def verify(raw):
    ext = extents(raw)
    cmd = "; ".join("echo %s $(dd if=/dev/disk/by-partlabel/super bs=4096 skip=%d count=%d 2>/dev/null | sha256sum)" % e for e in ext)
    out = subprocess.run(["ssh", "mac", "bitra-agent sh --timeout 700 '%s'" % cmd], capture_output=True, timeout=800, text=True).stdout
    got = {l.split()[0]: l.split()[1] for l in out.splitlines() if len(l.split()) >= 2}
    ok = True
    with open(raw, "rb") as f:
        for name, start, n in ext:
            f.seek(start * 4096)
            same = got.get(name) == hashlib.sha256(f.read(n * 4096)).hexdigest()
            print(name, "match" if same else "DIFFERS", flush=True)
            ok &= same
    return ok


def boot_rescue():
    rescue = A / "releases/a17-ncm-debug/rescue.img"
    digest = hashlib.sha256(rescue.read_bytes()).hexdigest()
    with open(rescue, "rb") as f:
        assert '"verified": true' in agent("stage --sha256 %s rescue.img" % digest, stdin=f)
    agent("adb -- -s e71c1ddc reboot bootloader")
    wait("fastboot", "fastboot -- devices", "e71c1ddc", 30, 4)
    assert '"ok": true' in agent("ramboot rescue.img")
    wait("rescue", "state", '"mode": "linux"')


def main():
    """--resume: an earlier run stopped while writing; the phone is still in the rescue system."""
    resume = "--resume" in sys.argv
    dest = A / "releases/a17-super-cycle"
    if not resume:
        run(sys.executable, A / "scripts/mksuper.py", dest, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    run(HOST / "simg2img", dest / "super.img", NEW)
    if resume:
        assert '"mode": "linux"' in agent("state"), "resume needs the phone in the rescue system"
    else:
        boot_rescue()
    base = stale(STATE, NEW)
    run(sys.executable, "-u", A.parent / "port/scripts/super_update.py", base, NEW)
    base.unlink()
    if not verify(NEW):
        sys.exit("super does not match; the phone stays in the rescue system")
    NEW.replace(STATE)
    for p in STATE.parent.glob("super-new.raw.delta*"):
        p.unlink()
    assert '"ok": true' in agent("to-fastboot")
    agent("reboot")
    wait("Android", "adb -- -s e71c1ddc shell 'getprop sys.boot_completed'", '"stdout": "1')


main()
