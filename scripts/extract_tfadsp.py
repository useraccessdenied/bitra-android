#!/usr/bin/env python3
"""extract_tfadsp.py : the NXP speaker protection settings of the stock ROM, for the kernel's q6afe driver.

Reads the stock calibration database (odm/etc/acdbdata/Speaker_cal.acdb) and writes records of
{u32 module, u32 parameter, u32 length, data padded to 4 bytes}: what the stock audio stack sends to the
DSP for 48 kHz speaker playback and for the amplifiers' feedback. The output is proprietary: it goes into
the untracked firmware tree and is never committed.

Usage: extract_tfadsp.py Speaker_cal.acdb [output]
"""
import struct
import sys
from pathlib import Path

RATE = 48000
DEVICES = (15, 102)     # ACDB ids: speaker playback, speaker feedback
OUT = Path(__file__).resolve().parents[2] / "port/third_party/firmware/qcom/sm8250/realme/bitra/tfadsp-speaker.bin"


def main():
    data = Path(sys.argv[1]).read_bytes()
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else OUT

    def u32(offset):
        return struct.unpack_from("<I", data, offset)[0]

    def chunk(name):
        at = data.find(name.encode())
        if at < 0:
            sys.exit(f"no {name} chunk: not a calibration database")
        return at + 12, u32(at + 8)

    pool = chunk("DATAPOOL")[0]
    lut = chunk("AFEILUT0")[0]
    # rows of (device, sample rate, offset into the definition table, offset into the offset table)
    rows = {}
    for i in range(u32(lut)):
        device, rate, dft, dot = struct.unpack_from("<4I", data, lut + 4 + 16 * i)
        rows[device, rate] = dft, dot

    records = bytearray()
    for device in DEVICES:
        dft, dot = rows[device, RATE]
        dft += chunk("AFEICDFT")[0]
        dot += chunk("AFEICDOT")[0]
        count = u32(dft)
        if u32(dot) != count:
            sys.exit(f"device {device}: tables disagree")
        for i in range(count):
            module, _instance, param = struct.unpack_from("<3I", data, dft + 4 + 12 * i)
            at = pool + u32(dot + 4 + 4 * i)
            body = data[at + 4:at + 4 + u32(at)]
            body += bytes(-len(body) % 4)
            records += struct.pack("<3I", module, param, len(body)) + body
            print(f"device {device}: module {module:#x} param {param:#x} {len(body)} bytes")

    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(records)
    print(f"wrote {out} ({len(records)} bytes)")


if __name__ == "__main__":
    main()
