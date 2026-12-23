# bitra HALs: first-boot list

Android 17 (LineageOS 24) on realme GT Neo 2 (SM8250), mainline-based 6.18 kernel, no Qualcomm/Oplus blobs.
Rules and instance names: `device/realme/bitra-mainline/HAL-CONTRACT.md`. Stock blobs: [BLOBS.md](BLOBS.md).

**Not verified:** `port/docs/27-hardware-status.md` could not be read, so no row says that hardware works.
Kernel nodes come from the contract, `ueventd.bitra.rc` and the HAL sources. Nothing was built.

Paths are relative to the a17 tree; `hi/` = `hardware/interfaces/`.
Effort is the work left, estimated: **0** = packaged AOSP module, **S** = days or less, **M** = about 1-2 weeks,
**L** = weeks or more.

| HAL | Version | AOSP default implementation | Kernel node on bitra | Kind | Effort |
|---|---|---|---|---|---|
| graphics | composer3 AIDL 5, allocator AIDL 3, mapper stable-C 5.0 | `external/drm_hwcomposer`, `external/minigbm` (no `hi/graphics/*/aidl/default`) | `/dev/dri/*`, `/dev/dma_heap/system*` | real (AOSP) | S; M if Mesa freedreno/turnip prebuilts need work (else ANGLE + SwiftShader) |
| health | AIDL 5 | `hi/health/aidl/default` | `/sys/class/power_supply/*`, read only (BQ28Z610 gauge) | real (`health/`) | S |
| light | AIDL 3 | `hi/light/aidl/default` | `/sys/class/backlight/*/brightness`, `/sys/class/leds/*` | real (`light/`) | S |
| vibrator | AIDL 4 | `hi/vibrator/aidl/default` | `/dev/input/event*` (EV_FF), `/sys/class/leds/vibrator/*` | real (`vibrator/`) | S |
| power | AIDL 7 | `hi/power/aidl/default` | none used yet (later `cpufreq/policy*`, `/sys/class/devfreq/*`) | stub (`power/`: INTERACTIVE only) | S to finish the stub, M for real boosts |
| thermal | AIDL 3 | `hi/thermal/aidl/default` (APEX `com.android.hardware.thermal`) | `/sys/class/thermal/*`, read only | real (`thermal/`) | S |
| usb + gadget | usb AIDL 4, gadget AIDL 2 | `hi/usb/aidl/default`, `hi/usb/gadget/aidl/default` | `/sys/class/typec/port0*`, `/sys/class/udc/*`, `/config/usb_gadget/g1` | real (`usb/` has IUsb only; no gadget source, `init.bitra.usb.rc` covers it) | S for IUsb, M for gadget |
| keymint / gatekeeper | keymint AIDL 5, gatekeeper AIDL 1 (+ secureclock 1, sharedsecret 1) | `hi/security/keymint/aidl/default` (`com.android.hardware.keymint.rust_nonsecure`), `hi/gatekeeper/aidl/software` (`com.android.hardware.gatekeeper.nonsecure`) | none | stub (software, **not hardware-backed**) | 0 |
| audio | core + effect AIDL 4 | `hi/audio/aidl/default` (APEX `com.android.hardware.audio`), `external/tinyalsa` | `/dev/snd/*` | real (`audio/`); card and routing unverified, see `audio/ALSA.md` | L (routing, speaker amp, jack) |
| wifi | IWifi AIDL 4; supplicant/hostapd tree default | `hi/wifi/aidl/default`, `external/wpa_supplicant_8` | nl80211 `wlan0` (ath11k, QCA6390) + linux-firmware | real (AOSP) | S |
| bluetooth | IBluetoothHci AIDL 1 | `hi/bluetooth/aidl/default` | `hci0` via HCI_CHANNEL_USER (hci_uart/btqca) | real (AOSP) | S |
| sensors | AIDL 3 | `hi/sensors/aidl/default` | `/sys/bus/iio/devices/iio:device*` | real (`sensors/`: light and proximity only, polled) | M; L if the sensors are only reachable through the SLPI DSP |
| memtrack | AIDL 1 | `hi/memtrack/aidl/default` (`com.android.hardware.memtrack`) | none | stub (AOSP example) | 0 |
| boot | AIDL 1 | `hi/boot/aidl/default` | none | skip (non-A/B: must not be declared) | 0 |
| radio | AIDL (modem 5) | no `default` under `hi/radio/aidl`; reference RIL code is in `hardware/ril`, emulator HAL in `device/generic/goldfish/hals/radio` | would be QRTR/QMI + IPA/rmnet | skip | L |
| camera | provider AIDL 4 | `hi/camera/provider/default` (external-camera provider, module name says V1) | would be `/dev/video*`, `/dev/media*` (CAMSS, `external/libcamera`) | skip | L |
| fingerprint | AIDL 5 | `hi/biometrics/fingerprint/aidl/default` (virtual HAL) | none known | skip | L, needs RE |
| gnss | AIDL 7 | `hi/gnss/aidl/default` (`gnss-service.example`, fake data) | would be modem QMI LOC over QRTR | skip | M-L |
| nfc | AIDL 2 | no `default` under `hi/nfc`; NXP code in `hardware/nxp` | would be an NXP NCI i2c node (`nxp-nci`) | skip | M |

Count (19 rows): **10 real, 3 stub, 6 skip**.

Also in the product, outside this list: `drm` clearkey (`android.hardware.drm-service.clearkey`, software).

## State of the sources here (2026-12-23)

- `audio/`, `health/`, `light/`, `vibrator/` have an `Android.bp`.
- `power/`, `sensors/`, `thermal/`, `usb/` have only a `.cpp`: no `Android.bp`, rc or VINTF fragment yet.
- There is no `bitra-hals.mk`, so the product currently takes every fallback in the contract: AOSP examples for
  audio, health, power and thermal; nothing for light, vibrator, usb and sensors.
