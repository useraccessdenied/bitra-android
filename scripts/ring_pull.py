#!/usr/bin/env python3
"""ring_pull.py OUT.txt : read the RAM log ring from the Alpine fallback into OUT.txt."""
import json, subprocess, sys

CMD = ("test -e /proc/xnulog || insmod /root/xnulog.ko pa=0xf0000000 size=0x800000; "
       "n=$(od -A n -t u4 -j 8 -N 4 /proc/xnulog); [ $n -gt 8388544 ] && n=8388544; "
       "head -c $((n+64)) /proc/xnulog | tail -c +65 | tr -d \"\\000\"")


def main():
    r = subprocess.run(["ssh", "mac", "bitra-agent sh --timeout 100 '%s'" % CMD], capture_output=True, timeout=150)
    out = r.stdout.decode(errors="replace")
    open(sys.argv[1], "w").write(out)
    print(r.returncode, len(out), "bytes")


main()
