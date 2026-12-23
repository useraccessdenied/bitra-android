# Stock Qualcomm/Oplus vendor daemons and what replaces them

**Source and limit.** The stock-a13 dump (`firmware/stock-a13/{v,o}-extract`) was **not readable** (outside the
allowed directories). This list comes from the blobs LineageOS extracted into `vendor/realme/{bitra,sm8250-common}`
(mostly from RMX3370/RMX3371 stock, per `proprietary-files.txt`). Stock daemons that LineageOS drops or builds from
source are missing here. Diff this against the dump's `bin/hw` and `etc/init` before calling it complete.

RE column: **YES** = an open replacement of that function needs reverse engineering. **partial** = basics have open
code or documented protocols, some features need RE. **-** = not needed. Replacements outside the a17 tree
(linux-msm tools, libssc, ModemManager, fastrpc) are from general knowledge and were not checked.

## HAL services (`vendor/bin/hw`, `odm/bin/hw`)

Each normally has a matching `.rc` in `etc/init`.

| Binary | Replaced by | RE |
|---|---|---|
| `android.hardware.keymaster@4.1-service-qti` | software KeyMint (`rust_nonsecure`) | YES for hardware-backed keys (QSEE TA protocol) |
| `android.hardware.gatekeeper@1.0-service-qti` | software gatekeeper (`nonsecure`) | YES for hardware-backed |
| `android.hardware.bluetooth@1.0-service-qti` | `android.hardware.bluetooth-service.default` + btqca | - |
| `android.hardware.gnss@2.1-service-qti` | none at first boot; later a GNSS AIDL HAL over QMI LOC | partial (assistance data) |
| `android.hardware.neuralnetworks@1.3-service-qti` | none (NNAPI CPU fallback) | YES for Hexagon acceleration |
| `android.hardware.drm@1.3-service.widevine` (odm) | clearkey only; Widevine is lost | YES (not worth attempting: needs the signed TA and keys) |
| `qcrild` | none at first boot; later a radio AIDL HAL over QMI (libqmi/ModemManager) | partial (Oplus/QTI extensions) |
| `vendor.display.color@1.0-service` | drm_hwcomposer; colour calibration dropped | partial (panel calibration) |
| `vendor.qti.hardware.display.composer-service` | `composer.hwc3-service.drm` | - |
| `vendor.qti.hardware.perf@2.2-service` | power HAL + schedutil | - |
| `vendor.qti.media.c2@1.0-service` | AOSP software codecs; later V4L2 Codec2 on Venus | - |
| `vendor.qti.hardware.qseecom@1.0-service` | none (mainline has Qualcomm TEE drivers) | YES for stock TAs |
| `vendor.qti.hardware.qteeconnector@1.0-service` | none | YES for stock TAs |
| `vendor.qti.hardware.soter@1.0-service` | none (Tencent Soter attestation) | YES, drop |
| `vendor.qti.hardware.alarm@1.0-service` | none (power-off alarm) | - |
| `vendor.qti.hardware.capabilityconfigstore@1.0-service` | none (config only) | - |
| `vendor.qti.hardware.sensorscalibrate@1.0-service` | none | partial |
| `vendor.oplus.hardware.biometrics.fingerprint@2.1-service` (odm; Goodix libs) | none; skip | **YES** (under-display Goodix, matching runs in a TA) |
| `vendor.oplus.hardware.biometrics.face@1.0-service` (odm) | none; skip | YES, drop |
| `vendor.oplus.hardware.oplusSensor@1.0-service` (odm) | `sensors-service.bitra` over IIO | **YES** for Oplus virtual sensors (under-display light/proximity) |
| `vendor.qti.secure_element@1.2-service` (odm) | NXP/AOSP secure_element HAL when NFC is added | partial |
| `vendor.qti.esepowermanager@1.1-service` (odm) | none; kernel NFC driver handles power | partial |

## Native daemons and scripts

| Binary (`vendor/bin` unless noted) | Job | Replaced by | RE |
|---|---|---|---|
| `qseecomd` | TEE listener (RPMB, storage) | none while keys are software | YES for stock TAs |
| `ssgqmigd`, `ssgtzd` | secure-element / TZ over QMI | none | YES, drop |
| `qrtr-ns` | QRTR name service | in-kernel `qrtr` | - |
| `rmt_storage` | modem EFS storage | linux-msm `rmtfs` (read-only mode: no firmware LUN writes) | - |
| `tftp_server` | firmware files for DSPs | linux-msm `tqftpserv` | - |
| `pd-mapper` | protection-domain map | in-kernel `qcom_pd_mapper` | - |
| `irsc_util` | IPC router security config | not needed with QRTR | - |
| `pm-service`, `pm-proxy`, `mdm_helper`, `ks`, `init.mdm.sh` | subsystem / external modem power | `remoteproc` | - |
| `adsprpcd`, `cdsprpcd` | FastRPC to ADSP/CDSP | `fastrpc` driver + open userspace, only if needed | - |
| `sensors.qti`, `sscrpcd`, `init.qcom.sensors.sh` | sensor DSP (SLPI) host | libssc (SSC over QRTR) if sensors are behind SLPI | partial (registry, calibration) |
| `oplus_sensor_fb`, `sensor_recover.sh` (odm) | Oplus sensor feedback/recovery | none | - |
| `vl53l1_daemon_main` (odm) | laser rangefinder for camera | none; later an IIO/V4L2 driver (ST's code is open) | - |
| `init.oplus.fingerprints.sh` (odm) | fingerprint vendor select | none | - |
| `cnss-daemon` | WLAN platform helper | ath11k + rfkill | - |
| `netmgrd`, `port-bridge`, `qti`, `adpl` | modem data path and USB bridging | ModemManager/netd + `rmnet`, `ipa` | partial |
| `qmipriod` | QMI thread priority | none | - |
| `cnd`, `mutualex` | Qualcomm connectivity policy | AOSP ConnectivityService | - |
| `dpmQmiMgr`, `system_ext/bin/dpmd`, `system_ext/bin/tcmd` | data power management | none | - |
| `ims_rtp_daemon`, `imsdatadaemon`, `imsqmidaemon`, `imsrcsd` | VoLTE/IMS | none | **YES** (no open IMS stack for this modem) |
| `loc_launcher`, `lowi-server`, `mlid`, `slim_daemon`, `xtra-daemon`, `xtwifi-client`, `xtwifi-inet-agent` | location assistance | AOSP location / network provider | - |
| `shsusrd` | QTI network shortcut | none | - |
| `msm_irqbalance` | IRQ placement | kernel defaults or AOSP-side affinity | - |
| `thermal-engine` | throttling | kernel thermal zones + thermal HAL | - |
| `time_daemon` | RTC offset from modem | AOSP time detection; wall clock may be wrong until network sync | partial |
| `init.qti.chg_policy.sh` | charging policy | kernel charger driver; never write charge current from userspace | **YES** for Oplus fast charge (kernel work) |
| `ppd`, `feature_enabler_client` | display post-processing, feature licence | none | - |
| `power_off_alarm` | power-off alarm | none | - |
| `vppservice` | video post-processing | none | - |
| `wfdhdcphalservice`, `wfdvndservice`, `wifidisplayhalservice`, `system_ext/bin/wfdservice` | Wi-Fi Display / HDCP | none | YES, drop |

## `etc/init` entries without their own binary above

- `ipa_fws.rc` loads IPA firmware: the mainline `ipa` driver does it.
- `vendor.qti.hardware.charger_monitor@1.0-service.rc`: the binary is not in the extract; kernel `power_supply` replaces it.
- `dataadpl.rc`, `dataqti.rc`, `init-qcril-data.rc`: start the data daemons above.
- `android.hardware.drm@1.1-service.wfdhdcp.rc`: Wi-Fi Display HDCP, drop.
- `odm/init.oplus.face.rc`: face unlock, drop.

## Needs reverse engineering (none block first boot)

1. Fingerprint: Goodix under-display HAL and its TA.
2. IMS daemons (VoLTE).
3. Oplus sensor service: under-display light/proximity behaviour.
4. QSEE stack (`qseecomd`, keymaster, gatekeeper, qseecom/qteeconnector): only for hardware-backed keys.
5. Oplus fast charging (kernel, not the script).
6. Camera libraries (`camera.qcom.so`, CamX/CHI; not daemons): sensor settings and tuning.
