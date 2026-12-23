# HAL contract: device/realme/bitra-mainline <-> hardware/bitra-hals

Owner of this file: device/product stream. HAL stream: append under "HAL agent notes", do not rewrite the table.

## Rules

1. **VINTF: every HAL ships its own `vintf_fragment_modules`** (as AOSP default HALs do). `manifest.xml` in this
   device holds only `target-level="202604"`. A HAL listed in both places is a duplicate-instance build error.
   So: no fragment = not declared = framework treats the HAL as absent, which is what we want for a missing HAL.
2. **Init rc: in the module's `init_rc`**, installed to `/vendor/etc/init/<module>.rc`. Nothing in this device
   starts HAL services by name.
3. **Binary path: `/vendor/bin/hw/<module name>`** (`vendor: true`, `relative_install_path: "hw"`). SELinux labels in
   `sepolicy/vendor/file_contexts` match exactly these names. A different name runs unlabelled and init refuses it.
4. **Selection.** The HAL stream creates `hardware/bitra-hals/bitra-hals.mk` with one line naming what builds today:

       BITRA_HALS := audio vibrator light health usb usb_gadget power thermal sensors

   Keys are the "key" column. A key that is not listed gets the fallback column. Only list a HAL once it compiles.
5. No `soong_namespace {}` in `hardware/bitra-hals` (otherwise tell me and I add PRODUCT_SOONG_NAMESPACES).
6. 64-bit only product (`core_64_bit_only.mk`): do not set `compile_multilib: "32"/"both"`.
7. Versions below are the newest frozen ones in this tree and all are inside the 202604/202704 matrices' ranges.
   Using an unfrozen version fails the VINTF check.

## HALs expected from hardware/bitra-hals

| key | AIDL interface / instance | version | module = binary name | fallback when the key is absent |
|---|---|---|---|---|
| `audio` | `android.hardware.audio.core.IModule/default`, `.IConfig/default` (optional `IModule/r_submix`) | 4 | `android.hardware.audio-service.bitra` | `com.android.hardware.audio` (AOSP example APEX) |
| `audio` | `android.hardware.audio.effect.IFactory/default` | 4 | same binary, or `android.hardware.audio.effect-service.bitra` | same APEX |
| `vibrator` | `android.hardware.vibrator.IVibrator/default` | 4 | `android.hardware.vibrator-service.bitra` | none (undeclared) |
| `light` | `android.hardware.light.ILights/default` | 3 | `android.hardware.light-service.bitra` | none (undeclared) |
| `health` | `android.hardware.health.IHealth/default` | 5 | `android.hardware.health-service.bitra` | `android.hardware.health-service.example` |
| `usb` | `android.hardware.usb.IUsb/default` | 4 | `android.hardware.usb-service.bitra` | none (undeclared) |
| `usb_gadget` | `android.hardware.usb.gadget.IUsbGadget/default` | 2 | `android.hardware.usb.gadget-service.bitra` | none: `init.bitra.usb.rc` handles `sys.usb.config` |
| `power` | `android.hardware.power.IPower/default` | 7 | `android.hardware.power-service.bitra` | `android.hardware.power-service.example` |
| `thermal` | `android.hardware.thermal.IThermal/default` | 3 | `android.hardware.thermal-service.bitra` | `com.android.hardware.thermal` (AOSP example APEX) |
| `sensors` | `android.hardware.sensors.ISensors/default` | 3 | `android.hardware.sensors-service.bitra` | none (undeclared) |

The audio key replaces the whole AOSP APEX, so it must provide the effect factory too.

## HALs taken from AOSP by this device (do not write these)

| interface | version | provider |
|---|---|---|
| `graphics.composer3.IComposer/default` | 5 | `android.hardware.composer.hwc3-service.drm` (external/drm_hwcomposer) |
| `graphics.allocator.IAllocator/default` | 3 | `android.hardware.graphics.allocator-service.minigbm` |
| native `mapper` / `minigbm` | 5.0 | `mapper.minigbm` |
| `bluetooth.IBluetoothHci/default` | 1 | `android.hardware.bluetooth-service.default` (opens the kernel hci0 through HCI_CHANNEL_USER) |
| `wifi.IWifi/default` | 4 | `android.hardware.wifi-service` with `libwifi-hal-fallback` |
| `wifi.supplicant` / `wifi.hostapd` | tree default | `wpa_supplicant`, `hostapd` (nl80211) |
| `security.keymint` 5, `secureclock` 1, `sharedsecret` 1 | | `com.android.hardware.keymint.rust_nonsecure` (software) |
| `gatekeeper.IGatekeeper/default` | 1 | `com.android.hardware.gatekeeper.nonsecure` (software) |
| `drm.IDrmFactory/clearkey` | 2 | `android.hardware.drm-service.clearkey` |
| `memtrack.IMemtrack/default` | 1 | `com.android.hardware.memtrack` |

Deliberately absent: `boot` (device is non-A/B; IBootControl must not be declared), radio, camera, gnss, nfc,
biometrics, power.stats.

## Kernel nodes and permissions granted

`ueventd.bitra.rc` and `sepolicy/vendor` open these to user `system`. Ask here if a HAL needs another node.

| HAL | nodes |
|---|---|
| audio | `/dev/snd/*` (system:audio, run the service as user `audioserver` group `audio`) |
| light | `/sys/class/backlight/*/brightness`, `/sys/class/leds/*/{brightness,trigger}` |
| vibrator | `/dev/input/event*` (group `input`, force-feedback EV_FF) and `/sys/class/leds/vibrator/*` |
| health | `/sys/class/power_supply/*` read only. **No writes to charger current controls** (project rule) |
| usb | `/sys/class/typec/*` |
| usb_gadget | `/config/usb_gadget/g1`, `/sys/class/udc/*` (find the UDC by listing the directory, do not hard-code it) |
| power | `/sys/devices/system/cpu/cpufreq/policy*/*`, `/sys/class/devfreq/*` |
| thermal | `/sys/class/thermal/*` read only |

`usb_gadget`: `init.bitra.usb.rc` creates `/config/usb_gadget/g1` with strings, `configs/b.1`, `functions/ffs.adb`,
`functions/ffs.mtp`, `functions/ffs.ptp`, `functions/ncm.gs6`. The HAL links functions and writes the UDC.
There is no `f_mtp`/`f_accessory` in a mainline kernel; MTP and PTP go through FunctionFS.

## HAL agent notes

(append here)
