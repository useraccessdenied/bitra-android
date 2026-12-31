#!/usr/bin/env python3
"""a17_deploy.py NAME BOOT.img : (images already built) make super, update the phone's changed blocks, RAM-boot, test.

The phone must be in the Alpine fallback.  releases/super-on-phone.raw is the unsparsed image of what `super` holds now.
"""
import subprocess, sys
from pathlib import Path

A = Path(__file__).resolve().parent.parent
STATE = A / "releases/super-on-phone.raw"


def run(*cmd, **kw):
    subprocess.run([str(c) for c in cmd], check=True, **kw)


def main():
    name, boot = sys.argv[1], Path(sys.argv[2]).resolve()
    dest, new = A / "releases/a17-super-cycle", A / "releases/super-new.raw"
    run(sys.executable, A / "scripts/mksuper.py", dest, stdout=subprocess.DEVNULL)
    run(A / "roms/lineageos/a17/out/host/linux-x86/bin/simg2img", dest / "super.img", new)
    run(sys.executable, "-u", A.parent / "port/scripts/super_update.py", STATE, new)
    new.replace(STATE)
    for suffix in (".delta", ".delta.sh"):
        Path(str(new) + suffix).unlink(missing_ok=True)
    run(sys.executable, "-u", A.parent / "port/scripts/ktest.py", name, boot, "--wait", "180")
    run(sys.executable, "-I", A / "scripts/a17_ringsum.py", A / "releases/ktest" / name / "ring.txt")


main()
