#!/usr/bin/env python3
"""Back up the phone's super partition over ssh in resumable 512 MiB chunks (zstd) with per-chunk sha256."""
import hashlib, os, subprocess, sys, time
HOST, DEV, SIZE = "bitra", "/dev/sda10", 10200547328
CH = 512 * 1024 * 1024
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
n = (SIZE + CH - 1) // CH
for i in range(n):
    p = os.path.join(out, f"super.{i:03d}.zst")
    if os.path.exists(p + ".ok"):
        continue
    want = min(CH, SIZE - i * CH)
    for attempt in range(8):
        cmd = f"sudo dd if={DEV} bs=1M skip={i*CH//1048576} count={(want+1048575)//1048576} 2>/dev/null | zstd -1 -T4 -c"
        r = subprocess.run(["ssh", "-o", "ConnectTimeout=15", "-o", "ServerAliveInterval=10", "-o", "ServerAliveCountMax=3", HOST, cmd], stdout=subprocess.PIPE)
        d = subprocess.run(["zstd", "-dc"], input=r.stdout, stdout=subprocess.PIPE)
        raw = d.stdout
        if r.returncode == 0 and d.returncode == 0 and len(raw) == want:
            h = hashlib.sha256(raw).hexdigest()
            # verify against the device
            v = subprocess.run(["ssh", "-o", "ConnectTimeout=15", HOST, f"sudo dd if={DEV} bs=1M skip={i*CH//1048576} count={(want+1048575)//1048576} 2>/dev/null | sha256sum"], stdout=subprocess.PIPE, text=True)
            if v.returncode == 0 and v.stdout.split()[0] == h:
                open(p, "wb").write(r.stdout)
                open(p + ".ok", "w").write(h + "\n")
                print(f"chunk {i+1}/{n} ok {h[:12]}", flush=True)
                break
        print(f"chunk {i} retry {attempt}", flush=True); time.sleep(10)
    else:
        sys.exit(f"chunk {i} failed")
print("DONE")
