# Android 17 bitra sensor integration

This is a private userdebug build for the owner of this exact registry. The vendor
image, target files, build cache and OTAs will contain proprietary configuration
and per-unit calibration. Keep all of them private and out of Git. On this
permissive build the vendor files are readable locally. Do not distribute them.

The included patch is relative to the a17 root. Apply it once, then stage once
before loading the product makefiles. The staging directory lives outside the
checkout. Only a symlink in the ignored vendor directory points there. Never
add the symlink or its target to Git. No staging is required for module-only
builds without the product patch.

```
patch --dry-run -p1 < hardware/bitra-hals/sensors/INTEGRATION.md
patch -p1 < hardware/bitra-hals/sensors/INTEGRATION.md
python3 device/realme/bitra-mainline/stage_ssc.py /var/home/kapil/projects/bitra
```

Build with the existing bitra_ml product settings and include the updated vendor
image and policy in the normal owner-approved deployment. The existing HAL
already owns ISensors/default v3 and its init service. The new service starts at
post-fs-data, waits for the SDSP node, seeds a private directory atomically and
registers a new listener on each init restart. Existing writable state wins over
the seed on subsequent boots. The virtual tree aliases vendor and ODM config,
serves socinfo and redirects both persist paths to private data. No persist
partition or firmware writes are needed. Existing SLPI firmware, QRTR, and
SMEM item 130 must be present before SSC discovery.

The device already includes handheld_core_hardware.xml for accelerometer and
compass. Only proximity wakes Android. The HAL exposes a fixed inventory before
discovery, so check actual events as well as enumeration. Power metadata is
provisional. Hardware FIFO batching and direct channels are not advertised.

## Evidence and checks

- Kernel include/uapi/misc/fastrpc.h line 15 and drivers/misc/fastrpc.c lines
  2145–2146 select the sensors PD. Generic attach is a different ioctl.
- port/docs/41-mobian-build.md line 90 describes the writable registry speedup.
  port/docs/lineage-reference/sensors.md lines 119–121 explain the device axes.
- The local libssc generated headers in port/build/mobian/devroot/usr/include/libssc
  and iio-sensor-proxy-rs/crates/ssc/src/{encode,decode}.rs describe the client
  framing. Standard measurement floats use m/s², rad/s, µT and lux. Proximity
  uses the near enum. Timestamps use the 19.2 MHz counter.
- Stock A13 sensors.ssc.so confirms flush request 2 at 0x5a9dc and event 129
  at 0x5fe80. The three calibration clients request 514 at 0x6545c, 0x79d28,
  0x83b88 and check event 1022 at 0x6716c, 0x7af64, 0x84dcc. In libsnsapi.so
  sns_cal_event serializes bias in field 1 and accuracy in field 4 at 0xff130
  and 0xff2a8. These binaries are reference material only.
- rpc/ imports the GPL-3.0-or-later listener and support crates from the
  local hexagonrpc-rs revision recorded in rpc/Android.bp. Android uses its
  own entry point and Bionic errno and page-size definitions.

After a cold boot, look for BitraRPC listener registration and BitraSSC readiness
for all five sensors. Register listeners with a sensor test app and inspect
dumpsys sensorservice. Verify face-up +Z and upright +Y near 9.8, positive
right-hand turns, changing magnetic field and lux, proximity 0/5 cm, flush
completion, screen-off proximity wake and wake-lock release. Verify recovery
after a normal restart and check AVCs before switching to enforcing.

## Product patch

```diff
diff --git a/device/realme/bitra-mainline/device.mk b/device/realme/bitra-mainline/device.mk
--- a/device/realme/bitra-mainline/device.mk
+++ b/device/realme/bitra-mainline/device.mk
@@ -91,6 +91,19 @@
     $(call bitra-hal,thermal,android.hardware.thermal-service.bitra,com.android.hardware.thermal) \
     $(call bitra-hal,sensors,android.hardware.sensors-service.bitra)
 
+# Owner-only sensor bundle. The symlink resolves outside the source checkout.
+ifneq ($(filter sensors,$(BITRA_HALS)),)
+BITRA_SSC := vendor/bitra-ssc-local
+ifeq ($(wildcard $(BITRA_SSC)/seed/sns_reg_version),)
+$(error Stage this handset's bundle with $(LOCAL_DEVICE)/stage_ssc.py first)
+endif
+BITRA_SSC_FILES := $(wildcard $(BITRA_SSC)/config/*.json $(BITRA_SSC)/socinfo/* \
+    $(BITRA_SSC)/sns_reg_config $(BITRA_SSC)/seed/sns_reg_version $(BITRA_SSC)/seed/registry/*)
+PRODUCT_PACKAGES += hexagonrpcd-bitra
+PRODUCT_COPY_FILES += $(foreach f,$(BITRA_SSC_FILES),$(f):$(TARGET_COPY_OUT_VENDOR)/etc/bitra-ssc/$(patsubst $(BITRA_SSC)/%,%,$(f)))
+PRODUCT_COPY_FILES += $(foreach t,gyroscope light proximity,frameworks/native/data/etc/android.hardware.sensor.$(t).xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.sensor.$(t).xml)
+endif
+
 # Software security HALs, DRM, memtrack
 PRODUCT_PACKAGES += \
     android.hardware.drm-service.clearkey \
diff --git a/device/realme/bitra-mainline/init/ueventd.bitra.rc b/device/realme/bitra-mainline/init/ueventd.bitra.rc
--- a/device/realme/bitra-mainline/init/ueventd.bitra.rc
+++ b/device/realme/bitra-mainline/init/ueventd.bitra.rc
@@ -3,6 +3,8 @@
 # The /dev/dri rule is repeated so that it does not depend on the system image.
 
 /dev/dri/*                0666   root       graphics
+
+/dev/fastrpc-sdsp         0600   system     system
 
 # IIO sensors
 /dev/iio:device*          0660   system     system
diff --git a/device/realme/bitra-mainline/init/init.bitra.rc b/device/realme/bitra-mainline/init/init.bitra.rc
--- a/device/realme/bitra-mainline/init/init.bitra.rc
+++ b/device/realme/bitra-mainline/init/init.bitra.rc
@@ -22,7 +22,17 @@
 on late-fs
     mount_all --late
 
+service vendor.bitra-ssc /vendor/bin/hexagonrpcd-bitra
+    class core
+    user system
+    group system
+    disabled
+    restart_period 2
+
 on post-fs-data
+    mkdir /data/vendor/bitra-ssc 0700 system system
+    restorecon_recursive /data/vendor/bitra-ssc
+    start vendor.bitra-ssc
     mkdir /data/vendor/wifi 0770 wifi wifi
     mkdir /data/vendor/wifi/wpa 0770 wifi wifi
     mkdir /data/vendor/wifi/wpa/sockets 0770 wifi wifi
diff --git a/device/realme/bitra-mainline/permissions/bitra-unavailable.xml b/device/realme/bitra-mainline/permissions/bitra-unavailable.xml
--- a/device/realme/bitra-mainline/permissions/bitra-unavailable.xml
+++ b/device/realme/bitra-mainline/permissions/bitra-unavailable.xml
@@ -2,6 +2,4 @@
 <!-- Features that handheld_core_hardware.xml declares but this build has no HAL or driver for. -->
 <permissions>
     <unavailable-feature name="android.hardware.camera" />
-    <unavailable-feature name="android.hardware.sensor.accelerometer" />
-    <unavailable-feature name="android.hardware.sensor.compass" />
 </permissions>
diff --git a/device/realme/bitra-mainline/sepolicy/vendor/file_contexts b/device/realme/bitra-mainline/sepolicy/vendor/file_contexts
--- a/device/realme/bitra-mainline/sepolicy/vendor/file_contexts
+++ b/device/realme/bitra-mainline/sepolicy/vendor/file_contexts
@@ -13,6 +13,10 @@
 /(vendor|system/vendor)/bin/hw/android\.hardware\.graphics\.allocator-service\.minigbm   u:object_r:hal_graphics_allocator_default_exec:s0
 /(vendor|system/vendor)/lib64/libgallium_dri\.so   u:object_r:same_process_hal_file:s0
 
+/(vendor|system/vendor)/bin/hexagonrpcd-bitra    u:object_r:vendor_bitra_ssc_exec:s0
+/dev/fastrpc-sdsp                               u:object_r:vendor_bitra_sdsp_device:s0
+/data/vendor/bitra-ssc(/.*)?                    u:object_r:vendor_bitra_ssc_data_file:s0
+
 # DRM: render nodes for every GL/Vulkan client, card nodes for the composer only.
 # /dev/input, /dev/snd, /dev/iio:device*, /vendor/firmware and /vendor/lib/modules
 # already get the right label from the platform policy.
diff --git a/device/realme/bitra-mainline/sepolicy/vendor/hal_sensors_default.te b/device/realme/bitra-mainline/sepolicy/vendor/hal_sensors_default.te
--- a/device/realme/bitra-mainline/sepolicy/vendor/hal_sensors_default.te
+++ b/device/realme/bitra-mainline/sepolicy/vendor/hal_sensors_default.te
@@ -1,4 +1,2 @@
-# IIO sysfs attributes (input_device access is in the platform policy)
-r_dir_file(hal_sensors_default, sysfs)
-allow hal_sensors_default iio_device:chr_file r_file_perms;
-get_prop(hal_sensors_default, vendor_bitra_prop)
+# SSC name service and QMI datagrams. Platform policy supplies wakelock_use.
+allow hal_sensors_default self:qipcrtr_socket create_socket_perms_no_ioctl;
diff --git a/device/realme/bitra-mainline/sepolicy/vendor/vendor_bitra_ssc.te b/device/realme/bitra-mainline/sepolicy/vendor/vendor_bitra_ssc.te
new file mode 100644
--- /dev/null
+++ b/device/realme/bitra-mainline/sepolicy/vendor/vendor_bitra_ssc.te
@@ -0,0 +1,12 @@
+type vendor_bitra_ssc, domain;
+type vendor_bitra_ssc_exec, exec_type, vendor_file_type, file_type;
+type vendor_bitra_sdsp_device, dev_type;
+type vendor_bitra_ssc_data_file, file_type, data_file_type;
+init_daemon_domain(vendor_bitra_ssc)
+
+allow vendor_bitra_ssc vendor_bitra_sdsp_device:chr_file { open read write getattr ioctl };
+allowxperm vendor_bitra_ssc vendor_bitra_sdsp_device:chr_file ioctl { 0x5203 0x5206 0x5208 };
+r_dir_file(vendor_bitra_ssc, vendor_configs_file)
+allow vendor_bitra_ssc vendor_data_file:dir search;
+allow vendor_bitra_ssc vendor_bitra_ssc_data_file:dir create_dir_perms;
+allow vendor_bitra_ssc vendor_bitra_ssc_data_file:file create_file_perms;
diff --git a/device/realme/bitra-mainline/stage_ssc.py b/device/realme/bitra-mainline/stage_ssc.py
new file mode 100644
--- /dev/null
+++ b/device/realme/bitra-mainline/stage_ssc.py
@@ -0,0 +1,81 @@
+"""Prepare a private bitra SSC source bundle for PRODUCT_COPY_FILES."""
+import hashlib
+import os
+from pathlib import Path
+import re
+import shutil
+import sys
+import tempfile
+
+# Same pruning as port/scripts/build_mobian_rootfs.py.
+DROP = re.compile(
+    r"(sxr2130_.*|wigig_sensing_0|pah_813x_0_reg|kona_bu52053nvx_0|bmi160|"
+    r"kona_qrd_bmi160|bmi26x_0|kona_qrd_bmi26x_0|kona_qrd_lsm6dsm|kona_qrd_lsm6dso|"
+    r"kona_sx932x_0|sx932x_0|kona_qrd_sx933x_0|kona_qrd_lps22hh_0|lps22hh_0|"
+    r"kona_qrd_tmd2725_0|stk3x5x_0|tcs3701|sns_heart_rate|sns_wrist_pedo|"
+    r"kona_qrd_cct|kona_qrd_cct_rear|kona_qrd_tcs3408_rear|tcs3408|"
+    r"kona_hdk_ak991x_0|kona_qrd_ak991x_0)\.json"
+)
+
+
+def digest(path):
+    return hashlib.sha256(path.read_bytes()).digest()
+
+
+def copy(source, dest):
+    if (source.is_symlink() or not source.is_file() or dest.exists()
+            or not re.fullmatch(r"[A-Za-z0-9_+-][A-Za-z0-9_.+-]*", source.name)):
+        raise ValueError(f"unexpected file {source.name}")
+    shutil.copyfile(source, dest)
+    if digest(source) != digest(dest):
+        raise ValueError(f"copy mismatch for {source.name}")
+
+
+def stage(base, out):
+    stock = base / "android/firmware/stock-a13"
+    vendor = stock / "v-extract/vendor/etc/sensors"
+    odm = stock / "o-extract/odm/etc/sensor/config"
+    registry = base / "port/third_party/sensors/registry"
+    for sub in ("config", "socinfo", "seed/registry"):
+        (out / sub).mkdir(parents=True)
+    for folder in (vendor / "config", odm):
+        for f in sorted(folder.iterdir()):
+            if f.suffix == ".json" and not DROP.fullmatch(f.name):
+                copy(f, out / "config" / f.name)
+    copy(vendor / "sns_reg_config", out / "sns_reg_config")
+    copy(registry / "sns_reg_version", out / "seed/sns_reg_version")
+    for f in sorted((registry / "registry").iterdir()):
+        copy(f, out / "seed/registry" / f.name)
+    for sub, count in (("config", 45), ("seed/registry", 563)):
+        if len(list((out / sub).iterdir())) != count:
+            raise ValueError(f"expected {count} files under {sub}")
+    for key, value in dict(hw_platform="MTP", platform_subtype="Unknown",
+                           platform_subtype_id=0, platform_version=65536,
+                           soc_id=356, revision="2.1").items():
+        (out / "socinfo" / key).write_text(f"{value}\n", encoding="ascii")
+
+
+def main():
+    if len(sys.argv) != 2 or not Path("build/envsetup.sh").is_file():
+        sys.exit("Run from a17 with the bitra workspace path as the only argument")
+    base = Path(sys.argv[1]).resolve(strict=True)
+    parent = (Path.home() / ".local/share").resolve()
+    if any((p / ".git").exists() for p in (parent, *parent.parents)):
+        sys.exit("Choose a staging location outside Git")
+    link = Path("vendor/bitra-ssc-local")
+    if link.is_symlink() or link.exists():
+        sys.exit("Already staged. Keep it or unlink only the local symlink before restaging")
+    os.umask(0o077)
+    parent.mkdir(parents=True, exist_ok=True)
+    out = Path(tempfile.mkdtemp(prefix="bitra-ssc-", dir=parent))
+    try:
+        stage(base, out)
+        link.symlink_to(out, target_is_directory=True)
+    except BaseException:
+        shutil.rmtree(out)
+        raise
+    print(f"Verified private bundle at {out}")
+
+
+if __name__ == "__main__":
+    main()
```
