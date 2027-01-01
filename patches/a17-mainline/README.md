# Mainline Android 17 (android17-6.18) source changes

- `kernel/`: on Google's `android17-6.18` (common). Apply 0001 (`git am`), then 0002 (`git apply`).
- `system_core`: memfd check without /proc (black WebView). `system_vold`: tmpfs /data in RAM tests.
- `external_tinyalsa_new`: PCM thresholds from the refined period size (playback restarted continuously).
- `hardware_interfaces`: with `ro.vendor.audio.hw_paced_output`, the example audio HAL writes straight to the PCM
  (choppy speaker playback). With `ro.vendor.audio.bitra_routes` it also sets the mixer routes itself
  (`BitraRoutes.cpp`), so that both microphones record.
- `external_drm_hwcomposer`: a minimum backlight level, so that brightness 0 does not black out the screen.
- `hardware_nxp_nfc`: NXP NFC HAL on the `nxp-nci-cdev` kernel driver; chip firmware download stays off unless enabled.
- Build with `scripts/a17_build.py` (unique build number), install with `scripts/a17_update.py`, flash `boot` with
  `scripts/a17_flash_boot.py`.
- Speaker protection (in kernel 0002) needs `scripts/extract_tfadsp.py` run on the stock `Speaker_cal.acdb`
  before `stage_kernel.py`; the output is proprietary and not in this repo.

Cause and measurements for the sound patches: bitra-port `docs/46-android17-6.18-bringup.md`.
