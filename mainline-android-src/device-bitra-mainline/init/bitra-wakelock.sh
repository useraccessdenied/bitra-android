#!/vendor/bin/sh
# Allow suspend, except while a computer has the USB gadget configured (s2idle drops adb) or persist.bitra.nosuspend=1.
held=
while true; do
    want=0
    [ "$(cat /sys/class/udc/a600000.usb/state 2>/dev/null)" = configured ] && want=1
    [ "$(getprop persist.bitra.nosuspend)" = 1 ] && want=1
    if [ "$want" != "$held" ]; then
        if [ "$want" = 1 ]; then echo bitra-usb > /sys/power/wake_lock; else echo bitra-usb > /sys/power/wake_unlock; fi
        held=$want
    fi
    sleep 5
done
