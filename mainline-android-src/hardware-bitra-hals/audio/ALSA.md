# bitra ALSA setup for the audio HAL

Nothing about the card has been verified. `port/docs/31*`, `32*`, the rootfs overlays and
`port/tools` were not readable (permission not granted) when this was written.

## What the HAL does (hardware/interfaces/audio/aidl/default)
- Opens card 0, PCM device 0 (`primary/PrimaryMixer.h`). A device port address
  `CARD_<c>_DEV_<d>` overrides the PCM (`primary/StreamPrimary.cpp`), not the mixer card.
- Touches only these mixer controls, if present (`alsa/Mixer.cpp`): `Master Playback
  Switch/Volume`, `Headphone`/`Headset`/`PCM Playback Volume`, `Capture Switch/Volume`.
- Sets no routing controls, and all ports share one PCM. Earpiece/speaker/headset
  switching and jack detection still need to be written.
- With no working card: `ro.boot.audio.tinyalsa.ignore_output=true` and
  `ro.boot.audio.tinyalsa.simulate_input=true` select the stub driver.

## To collect (Linux on the phone)
`cat /proc/asound/cards /proc/asound/pcm`, `tinymix -D 0 contents`, and the UCM verb files.
Mainline SM8250 (q6asm/q6routing) normally needs a route such as
`<BACKEND> Audio Mixer MultiMedia1` switched on before PCM 0 makes sound (from general
knowledge). The backend, codec and speaker amplifier controls for bitra are unknown.
