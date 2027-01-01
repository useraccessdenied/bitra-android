#!/usr/bin/env python3
"""a17_flash_boot.py IMG : flash IMG to `boot` on the installed phone, read it back from the RAM rescue system,
then reboot into Android. RAM-boot test IMG first; keep the previous image for rollback. Stdlib only."""
import hashlib, subprocess, sys, time
from pathlib import Path

A = Path(__file__).resolve().parent.parent


def agent(args, stdin=None, timeout=300):
    out = subprocess.run(["ssh", "mac", "bitra-agent " + args], stdin=stdin, capture_output=True, timeout=timeout).stdout.decode(errors="replace")
    print("$", args.split()[0], "->", " ".join(out.split())[:200], flush=True)
    return out


def wait(args, want, tries=40, pause=6):
    for _ in range(tries):
        time.sleep(pause)
        out = agent(args)
        if want in out:
            return out
    sys.exit("timeout: " + args)


def stage(path, name):
    with open(path, "rb") as f:
        assert '"verified": true' in agent("stage --sha256 %s %s" % (hashlib.sha256(path.read_bytes()).hexdigest(), name), stdin=f)


def main():
    img = Path(sys.argv[1])
    data = img.read_bytes()
    stage(img, "boot-new.img")
    stage(A / "releases/a17-ncm-debug/rescue.img", "rescue.img")
    agent("adb -- -s e71c1ddc reboot bootloader")
    wait("fastboot -- devices", "e71c1ddc", 30, 4)
    assert '"ok": true' in agent("flash boot boot-new.img")
    assert '"ok": true' in agent("ramboot rescue.img")
    wait("state", '"mode": "linux"')
    out = agent("sh 'head -c %d /dev/disk/by-partlabel/boot | sha256sum'" % len(data))
    if hashlib.sha256(data).hexdigest() not in out:
        sys.exit("boot readback does not match; the phone stays in the rescue system")
    print("boot readback matches")
    assert '"ok": true' in agent("to-fastboot")
    agent("reboot")
    wait("adb -- -s e71c1ddc shell 'getprop sys.boot_completed'", '"stdout": "1')


main()
