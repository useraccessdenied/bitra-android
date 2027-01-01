"""Prepare a private bitra SSC source bundle for PRODUCT_COPY_FILES."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

# Keep the fitted rear ALS platform alongside the private registry seed.
DROP = re.compile(
    r"(sxr2130_.*|wigig_sensing_0|pah_813x_0_reg|kona_bu52053nvx_0|bmi160|"
    r"kona_qrd_bmi160|bmi26x_0|kona_qrd_bmi26x_0|kona_qrd_lsm6dsm|kona_qrd_lsm6dso|"
    r"kona_sx932x_0|sx932x_0|kona_qrd_sx933x_0|kona_qrd_lps22hh_0|lps22hh_0|"
    r"kona_qrd_tmd2725_0|stk3x5x_0|tcs3701|sns_heart_rate|sns_wrist_pedo|"
    r"kona_qrd_cct|kona_qrd_tcs3408_rear|tcs3408|"
    r"kona_hdk_ak991x_0|kona_qrd_ak991x_0)\.json"
)


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def copy(source, dest):
    if (source.is_symlink() or not source.is_file() or dest.exists()
            or not re.fullmatch(r"[A-Za-z0-9_+-][A-Za-z0-9_.+-]*", source.name)):
        raise ValueError(f"unexpected file {source.name}")
    shutil.copyfile(source, dest)
    if digest(source) != digest(dest):
        raise ValueError(f"copy mismatch for {source.name}")


def stage(base, out):
    stock = base / "android/firmware/stock-a13"
    vendor = stock / "v-extract/vendor/etc/sensors"
    odm = stock / "o-extract/odm/etc/sensor/config"
    registry = base / "port/third_party/sensors/registry"
    for sub in ("config", "socinfo", "seed/registry"):
        (out / sub).mkdir(parents=True)
    for folder in (vendor / "config", odm):
        for f in sorted(folder.iterdir()):
            if f.suffix == ".json" and not DROP.fullmatch(f.name):
                copy(f, out / "config" / f.name)
    copy(vendor / "sns_reg_config", out / "sns_reg_config")
    copy(registry / "sns_reg_version", out / "seed/sns_reg_version")
    for f in sorted((registry / "registry").iterdir()):
        copy(f, out / "seed/registry" / f.name)
    for sub, count in (("config", 46), ("seed/registry", 563)):
        if len(list((out / sub).iterdir())) != count:
            raise ValueError(f"expected {count} files under {sub}")
    for key, value in dict(hw_platform="MTP", platform_subtype="Unknown",
                           platform_subtype_id=0, platform_version=65536,
                           soc_id=356, revision="2.1").items():
        (out / "socinfo" / key).write_text(f"{value}\n", encoding="ascii")


def main():
    if len(sys.argv) != 2 or not Path("build/envsetup.sh").is_file():
        sys.exit("Run from a17 with the bitra workspace path as the only argument")
    base = Path(sys.argv[1]).resolve(strict=True)
    parent = (Path.home() / ".local/share").resolve()
    if any((p / ".git").exists() for p in (parent, *parent.parents)):
        sys.exit("Choose a staging location outside Git")
    link = Path("vendor/bitra-ssc-local")
    if link.is_symlink() or link.exists():
        sys.exit("Already staged. Keep it or unlink only the local symlink before restaging")
    os.umask(0o077)
    parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="bitra-ssc-", dir=parent))
    try:
        stage(base, out)
        link.symlink_to(out, target_is_directory=True)
    except BaseException:
        shutil.rmtree(out)
        raise
    print(f"Verified private bundle at {out}")


if __name__ == "__main__":
    main()
