#!/usr/bin/env python3
"""a17_cycle.py NAME [BOOT.img] : build the images, make super, update the phone's changed blocks, RAM-boot, summarise the log.

The phone must be in the Alpine fallback.  releases/super-on-phone.raw is the unsparsed image of what `super` holds now.
"""
import os, subprocess, sys
from pathlib import Path

A = Path(__file__).resolve().parent.parent
ROOT = A.parent
TREE = A / "roms/lineageos/a17"
STATE = A / "releases/super-on-phone.raw"


def run(cmd, **kw):
    subprocess.run([str(c) for c in cmd], check=True, **kw)


def main():
    name = sys.argv[1]
    boot = Path(sys.argv[2] if len(sys.argv) > 2 else A / "releases/a17-ncm-debug/android-t12.img").resolve()
    env = dict(os.environ, LINEAGE_BUILD="bitra_ml", TARGET_PRODUCT="lineage_bitra_ml", TARGET_RELEASE="cp2a",
               TARGET_BUILD_VARIANT="userdebug",
               WITH_ADB_INSECURE="true")  # bring-up only
    log = A / "logs" / ("ml-%s.log" % name)
    with open(log, "w") as f:
        if subprocess.run(["bash", "-c", "source build/envsetup.sh >/dev/null && m systemimage systemextimage productimage vendorimage"], cwd=TREE, env=env,
                          stdout=f, stderr=subprocess.STDOUT).returncode:
            sys.exit("build failed, see %s" % log)
    dest = A / "releases/a17-super-cycle"
    run([sys.executable, A / "scripts/mksuper.py", dest], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    new = A / "releases/super-new.raw"
    run([TREE / "out/host/linux-x86/bin/simg2img", dest / "super.img", new])
    run([sys.executable, ROOT / "port/scripts/super_update.py", STATE, new])
    new.replace(STATE)
    Path(str(new) + ".delta").unlink(missing_ok=True)
    Path(str(new) + ".delta.sh").unlink(missing_ok=True)
    run([sys.executable, ROOT / "port/scripts/ktest.py", name, boot, "--wait", "180"])
    run([sys.executable, "-I", A / "scripts/a17_ringsum.py", A / "releases/ktest" / name / "ring.txt"])


main()
