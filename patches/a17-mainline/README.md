# Mainline Android 17 (android17-6.18) source changes

- `kernel/`: on Google's `android17-6.18` (common). Apply 0001 (`git am`), then 0002 (`git apply`).
- `system_core`: memfd check without /proc (black WebView). `system_vold`: tmpfs /data in RAM tests.
- `external_tinyalsa_new`: PCM thresholds from the refined period size (playback restarted continuously).
- `hardware_interfaces`: with `ro.vendor.audio.hw_paced_output`, the example audio HAL writes straight to the PCM
  (choppy speaker playback).

Cause and measurements for the sound patches: bitra-port `docs/46-android17-6.18-bringup.md`.
