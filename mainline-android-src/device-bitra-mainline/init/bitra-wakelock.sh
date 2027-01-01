#!/vendor/bin/sh
# Allow suspend except while a computer has configured the gadget or the override is set.
# DWC3 can stay configured after unplug. A charger can also have the device role.
# Bind each observed configuration to one partner inode, even across quick swaps.
# UDC state notifications also catch enumeration between five-second checks.
state=/sys/class/udc/a600000.usb/state
# Unlocking a name that has never been acquired returns EINVAL.
case " $(cat /sys/power/wake_lock 2>/dev/null) " in
    *" bitra-usb "*) held=1 ;;
    *) held=0 ;;
esac
configured_for=
while true; do
    inotifyd - "${state}:c"
    sleep 5
done | while true; do
    want=0
    partner=$(stat -Lc %i /sys/class/typec/port0-partner 2>/dev/null)
    role=$(cat /sys/class/typec/port0/data_role 2>/dev/null)
    case "$(cat "$state" 2>/dev/null)" in
        configured)
            [ -n "$partner" ] || configured_for=detached
            [ -n "$configured_for" ] || configured_for=$partner
            if [ "$partner" = "$configured_for" ]; then
                case "$role" in *'[device]'*) want=1 ;; esac
            fi
            ;;
        'not attached'|attached|powered|default|addressed) configured_for= ;;
    esac
    [ "$(getprop persist.bitra.nosuspend)" = 1 ] && want=1
    if [ "$want" != "$held" ]; then
        if [ "$want" = 1 ]; then
            echo bitra-usb > /sys/power/wake_lock
        else
            echo bitra-usb > /sys/power/wake_unlock
        fi && held=$want
    fi
    if read -r -t 5 event path && [ "$event" = c ]; then
        configured_for=
    fi
done
