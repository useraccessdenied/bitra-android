#!/system/bin/sh
# Bring-up only: one kmsg record per line (long writes to /dev/kmsg are rejected), restarted if logcat dies.
while true; do
    /system/bin/logcat -b crash -b main -b system -v brief drmhwc:E dex2oat64:E PackageParsing:E UserSystemPackageInstaller:E '*:W' | while read -r line; do
        echo "LC ${line:0:800}" > /dev/kmsg
    done
    sleep 1
done
