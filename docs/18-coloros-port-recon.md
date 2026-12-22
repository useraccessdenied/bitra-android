# ColorOS port recon (2026-12-23)

Goal (owner): port ColorOS 17 (Android 17, "Fluid Design", frosted/Liquid-Glass-like UI) to the Realme GT Neo 2 (RMX3370, bitra).

## Reference: Sai's ColorOS 16 port for RMX3370
- File: `ref/coloros16-saichaitanya/ColorOS16.0.10_RMX3370.zip` (moved here from `~/projects/bitra/`; 6.8 GB; sha256 in `SHA256SUMS`, 3559c386...cdd5).
  Unpacked with `android/scripts/unpack_blockota.py` into `ref/coloros16-saichaitanya/extracted/*.img` (all EROFS); file trees via `fsck.erofs --extract` in `ref/coloros16-saichaitanya/props/`. Both are derived data, re-creatable from the zip.
- It is a full block OTA (recovery install, dynamic-partition op list), not a source tree. Banner: "ColorOS 16 / OxygenOS 16, Official Port for realme GT Neo 2, Maintained by Sai".
- `META-INF/com/android/metadata` is STALE (still the stock A13 OTA RMX3370_11.F.16, Jan 2024). Do not trust it.
- Real contents (from the images' build.prop):
  - system/system_ext = generic Oplus "ossi" image, Android 16 (SDK 36, BP2A.250605.015), security patch 2026-08-01, built 2026-08-11. oplusrom V16.1.0 (display string patched to "16.0.10 | BlameSai").
  - my_product/my_stock/my_region/my_manifest/my_heytap/my_bigball/my_carrier/my_engineering: ColorOS 16.1 for RMX3370, my_product type 2169A, my_stock export_OPPO. my_manifest declares RMX3370 / RE879AL1.
  - vendor = STOCK Android 12 kona vendor (`qti/kona/kona:12/RKQ1.211119.001`, oplus base 10.3.00113103.2024101417373727785368). odm is RE879AL1 (OPPO).
  - firmware-update/*.img (abl, aop, modem, tz, xbl, ...) are the stock 2023-24 firmware, unchanged. boot.img and dtbo.img are rebuilt 2026-09-20 by the porter.
- So the recipe is: keep stock vendor+odm+firmware, replace system/system_ext/product/my_* with a newer Oplus ossi + my_* set, rebuild boot/dtbo to match.

## What it means for ColorOS 17
- ColorOS 17 = Android 17, announced 2026-09-17 (China), global rollout from 2026-10-13, first on Find X10 / OnePlus 16 (web reports; not verified against Oplus). Shared across Oppo/OnePlus/Realme.
- Because Oplus ships a generic ossi system image, a port needs a donor ColorOS 17 firmware package (system, system_ext, product, my_*). We have none yet. A Qualcomm Oplus device with a 17 build is needed.
- UNVERIFIED risks, check before committing to the plan:
  1. Android 17 framework vs the A12 (FCM level 5) vendor: does 17 still accept a vendor frozen at A12, or does the donor's ossi need a compat shim? Sai's A16-on-A12 works, A17 is the open question.
  2. Kernel: stock kona kernel is 5.4. Check the A17 minimum kernel / GKI requirement for the framework.
  3. Our own LineageOS A16/A17 trees already boot on this vendor (android/roms/lineageos), a useful baseline for 1 and 2.
  4. Oplus-specific HAL/service dependencies in the new my_* (display/HWC, fingerprint UDFPS, audio ACDB, modem) versus the A12 odm/vendor.

## Next steps (proposed)
1. Diff Sai's tree against stock A13 RMX3370 (system props, init rc, SELinux, vintf) to list what the porter changed (patches to build.prop, fstab, boot ramdisk).
2. Find a ColorOS 17 donor package, check its ossi FCM/kernel requirements.
3. Boot Sai's ColorOS 16 on the phone first (recovery sideload is destructive on `super`; needs owner approval per CLAUDE.md rules), to learn what works on this hardware.

## Diff against stock A13 (2026-12-23) - corrections to the above
- Stock kernel is **4.19.157** (not 5.4). Sai's boot.img carries a custom **4.19.325-Sixteen** kernel (built 2026-09-19, gzip, 58 MB, own dtb) plus a ramdisk with fstab.qcom/oplus.fstab, avb, debug_ramdisk. So Android 16 userspace runs on a patched 4.19 here; the GKI/6.x question is open only for A17.
- vendor.img: the stock A13 vendor (RMX3370 F.18-ish) with tiny edits: 2658 files identical, 16 changed (init.qcom.post_boot.sh, media_codecs, perf config, vendor sepolicy cil/contexts, libqti-perfd, libril-qc-hal-qmi, WifiResTarget overlay), 8 added (vpp 2.0, oplus radio ndk lib, 5 overlay apks). The "kona/12" fingerprint is only the vendor build.prop string.
- odm.img: heavily replaced with a newer Oplus odm (568 files added, 86 changed, 10 stock files dropped): new AIDL HALs (touch V2, charger V6, urcc, wifi-aidl, power.stats), new camera config, QNN/HTP V79 libs, new precompiled_sepolicy. These are what make the A16 framework accept the old vendor.
- Raw diffs: scratchpad `diff-vendor.txt`, `diff-odm.txt` (script `treediff.py`). Not diffed yet: system/system_ext/product/my_* (stock A13 full system is not on disk; only vendor/odm/boot/dtbo are in firmware/stock-a13).
- Not diffed yet: dtbo, sepolicy, init rc of boot ramdisk, kernel config.

## Android 17 kernel and vendor requirements (2026-12-23, from our a16/a17 LineageOS trees + Sai's apex)
Sources: `roms/lineageos/a17/packages/modules/Connectivity/bpf/loader/NetBpfLoad.cpp` (+ `headers/include/bpf/BpfUtils.h`, `netbpfload.rc`), `hardware/interfaces/compatibility_matrices/`, `kernel/configs/`, and web (source.android.com "android17-6.18 release builds").
- Kernel floors enforced by the netd BPF loader (exit code != 0 when below): A11-T 4.9, U 4.14, V (15) 4.19, 25Q2 = API 36.0 (Android 16) **5.4**, 25Q4 = API 36.1 **5.10**, **26Q4 = API 37.1 (Android 17 QPR1) 5.15**. Android 17.0 (API 37.0, 26Q2) therefore needs >= 5.10 and 17 QPR1 and later >= 5.15. The a16 tree downgrades the 25Q4 check to a warning but still returns an error for 25Q2 < 5.4; the a17 tree makes all of them fatal. Also 32-bit kernels are rejected from 25Q2.
- Failure mode: `bpfloader` service has `reboot_on_failure reboot,netbpfload-missing`; netd waits on `bpf.progs_loaded`. Not tested what a failing check does on a booted phone.
- Sai's ColorOS 16 runs Android 16 (36.0, needs 5.4) on kernel 4.19.325 and its tethering apex binary still contains the 25Q2/5.4 string, so it bypasses the gate somehow (patched kernel uname? patched binary? not found yet). OPEN: disassemble `netbpfload` from `system/system/apex/com.google.android.tethering_compressed.apex` (payload is ext4, `debugfs dump /bin/netbpfload`) to see how.
- Supported GKI branches for Android 17 (web): android17-6.18, android16-6.12, android15-6.6, android14-6.1, plus 5.15 branches; the 5.10 branches only in 17.0.
- Kernel feature config: `kernel/configs/{b,c,d}/android-6.12|6.18` hold the required fragments (android-base.config + conditional xml); older levels t(13): 4.14-5.15, u(14): 5.15/6.1, v(15): 6.6. Android 17's matrix files (a17 tree) are 202404, 202504, 202604, 202704, 7, 8: the legacy level 5 (R) and 6 (S) matrices were REMOVED from AOSP in 17. Oplus's A16 ossi (Sai) still ships matrices 5, 6, 7, 8, 202404, 202504 (kernel lists inside: 5 -> 5.4.61, 6 -> 4.19.191/5.4.86/5.10.43, 7 -> 5.10.107/5.15.41, 8 -> 5.15/6.1, 202504 -> 6.12). Our vendor manifest says `target-level="5"`.
- VINTF is data in /system/etc/vintf: a donor ossi that lacks matrix 5 can be given the legacy 5/6 matrix files (we have them in the a16 tree) as long as the framework code still accepts the old HAL versions. HIDL HAL interfaces (audio 2-7.1, composer 2.1-2.4) are still present in the a17 tree.
- Our own LineageOS 17 trees (lineage-24.0) already built for bitra ("A16/A17 verified working", worklog 2026-11-17); check how they cope with the 4.19 kernel before assuming a blocker.
- Conclusion so far: 4.19 is below the A17 floor (5.10 / 5.15). Options: (a) patch/skip the netbpfload gate and live without BPF (unknown consequences for netd/data accounting), (b) a newer vendor-ABI kernel (5.4/5.10 is not enough for 17 QPR1; 5.15+ needed), (c) mainline-style kernel (>= 6.1) with Android config + out-of-tree msm drivers. 6.18 is not required: 5.15 is the stated floor.
