#!/usr/bin/env python3
"""a17_build.py : modules -> stage -> system, system_ext, product and vendor images, with a unique build number.

The build number makes the fingerprint change on every build, so Android drops its parsed-package cache; with a fixed
"eng.<user>" it kept manifests parsed by earlier builds (NFC lost `persistent` that way). Then run a17_update.py.
"""
import os, subprocess, sys, time
from pathlib import Path

A = Path(__file__).resolve().parent.parent
K, OUT, A17 = A / "roms/mainline-android/ack-6.18", A / "roms/mainline-android/out/kernel", A / "roms/lineageos/a17"


def main():
    env = dict(os.environ, PATH=str(A17 / "prebuilts/clang/host/linux-x86/clang-r596125/bin") + ":" + os.environ["PATH"])
    subprocess.run(["make", "-C", K, "O=%s" % OUT, "ARCH=arm64", "LLVM=1", "-j24", "modules"], env=env, check=True)
    subprocess.run([sys.executable, A / "scripts/stage_kernel.py"], cwd=A, check=True)
    env = dict(os.environ, LINEAGE_BUILD="bitra_ml", TARGET_PRODUCT="lineage_bitra_ml", TARGET_RELEASE="cp2a",
               TARGET_BUILD_VARIANT="userdebug", WITH_ADB_INSECURE="true", BUILD_NUMBER=time.strftime("bitra.%Y%m%d.%H%M"))
    subprocess.run(["bash", "-c", "source build/envsetup.sh >/dev/null && m systemimage systemextimage productimage vendorimage"],
                   cwd=A17, env=env, check=True)
    bad = [str(p) for p in (A17 / "out/target/product/bitra-mainline/vendor").rglob("sn1*") if p.is_file()]
    if bad:
        sys.exit("NFC chip firmware in the vendor image, do not install: %s" % bad)


main()
