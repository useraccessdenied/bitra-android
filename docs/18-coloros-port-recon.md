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

## netbpfload disassembly and how our A17 build handles it (2026-12-23)
- Sai's A16 apex binary (`com.google.android.tethering_compressed.apex`, payload ext4): the gates are real and live. api_level_full (max of sdk_full and first_api_level props, plus 1 if codename != REL) is compared against 3299/3399/3499/3599/3609 and stored in globals at +0x11c..+0x128 (T/U/V/25Q2/25Q4); then `lsr w10,kver,#18; cmp #0x140` (5.4) returns 6, `cmp #0x284` (5.10) returns 7, V check `cmp #0x412` (4.19) returns 5. So the binary is stock; the bypass is NOT in the code path I could see. This apex only carries a `netbpfload.33rc` (service `mdnsd_netbpfload`), no rc for the A16 `bpfloader` override; so which binary runs as `bpfloader` on that image is unresolved (static analysis only). Needs a boot log (`logcat -s netbpfload`) from Sai's image to settle.
- Our own A17 (lineage-24.0, sdk_full 37.0, kernel 4.19.325 Lineage "entropy" tree with KernelSU/SUSFS) ships the same gates: its built `com.android.tethering.capex` contains 25Q2 5.4 / 25Q4 5.10 / 26Q4 5.15 strings, system `netbpfload.rc` is stock. Yet the owner verified A17 works on 2026-11-17 (worklog line 162). We have no logcat of netbpfload from those boots in `android/logs`. UNRESOLVED how it passes. Candidates: SUSFS uname spoofing (CONFIG_KSU_SUSFS_SPOOF_UNAME=y, off unless the manager sets it), an init/apex ordering effect, or the check path not being reached. Next: boot the A17 zip (releases/a17-latest) and read `logcat -b all | grep netbpfload` plus `uname -r`; that is also the quickest answer for Sai's image.

## Feasibility: kernel 6.18 (2026-12-23, read-only analysis)
- Two different meanings:
  1. Forward-port the downstream 4.19 Lineage/CAF kernel to 6.18 (kgsl, techpack display/audio/camera, Oplus drivers, vendor ioctl ABI): NOT feasible in practice. Qualcomm never shipped a 5.10+ msm-kernel for kona; each techpack is tied to 4.19 internals (ION, ashmem-era APIs, qtaguid-era netfilter). Months of work with no upstream help, and the Oplus HALs still expect the old ioctls.
  2. Carry our MAINLINE tree (`android/roms/mainline/linux`, branch `bitra`, base 7.2.0, 42 commits of ours, 36 files, +3601 lines, mostly DT, haptics/touch/charger drivers) and make it an Android-capable kernel by adding the android-base fragments (kernel/configs/d/android-6.18). Feasible. Mainline already runs bitra's hardware (docs/27): UFS, display (DPU/DSI), GPU (freedreno/turnip), touch, Wi-Fi/BT (ath11k QCA6390), audio (partial), ADSP, modem partially.
- Rebasing the 42 patches from 7.2 to the 6.18 LTS branch is a small job (days, not weeks), and gives stable-backported LTS security fixes through 2027+ instead of a short-lived non-LTS 7.x. Our 7.2 is already newer than 6.18, so 6.18 is only worth it for LTS/Android-common (android17-6.18 GKI) alignment, not for hardware support. Decide before porting more.
- Android on upstream kernels has precedent: AOSP db845c and RB5 (SM8250 family) use drm_hwcomposer + Mesa freedreno + minigbm + upstream audio; no Qualcomm vendor stack.
- The catch for ColorOS: ColorOS userspace needs the Oplus vendor/odm HALs (display feature, power/perf, charger, touch, fingerprint, camera, RIL/IPA) built against downstream kernel interfaces. On a mainline kernel those HALs have nothing to talk to, so each needs a stub or a replacement: display (drm_hwcomposer + Mesa instead of the Qualcomm composer), audio (ACDB-free Q6 ASoC path), modem (our sdx55d + ModemManager, not qcril), camera (CAMSS not working yet), fingerprint (no mainline driver). Boot to a ColorOS UI with software/Mesa graphics is plausible; full hardware parity is a big project.
- Android floor on mainline: binder is upstream, ashmem is gone (memfd), ION replaced by dma-buf heaps, f2fs/erofs/dm-verity/fs-verity upstream. INCREMENTAL_FS (incfs) is NOT upstream; check whether the 6.18 android-base.config requires it before committing (the file in our tree is empty by grep, check the xml conditional and the android-common branch).
- Netbpfload on mainline: 5.15+ satisfied, so the Android 17 BPF gate disappears entirely.
- Recommendation: (a) first run Sai's ColorOS 16 and our A17 on the existing 4.19 kernel to settle the BPF question and learn which HALs break; (b) if the goal is a sustainable base, plan the mainline-Android path (meaning 2), using 6.18 LTS only if you want LTS; do not try meaning 1.
