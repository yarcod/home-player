#!/usr/bin/env bash
# Arm Wake-on-LAN (magic packet) on every wired Ethernet interface so Home
# Assistant can wake the Home Player TV box from suspend (the box has no CEC,
# so power is orchestrated over the network instead).
#
# Runs as root (ethtool -s needs CAP_NET_ADMIN). Install + enable via
# systemd/home-player-wol.service. Idempotent: safe to run on every boot.
set -euo pipefail

armed_any=0
for path in /sys/class/net/*; do
    iface=$(basename "$path")
    # Physical devices only (skip virtual: bridges, veth, tun/tap, wireguard).
    [ -e "$path/device" ] || continue
    # Wired only — Wake-on-LAN over Wi-Fi is unreliable and usually unsupported.
    case "$iface" in
        lo|wl*|docker*|veth*|virbr*|br-*|wt*|ipid*|tun*|tap*) continue ;;
    esac
    # Only touch interfaces whose hardware advertises WoL support.
    if ethtool "$iface" 2>/dev/null | grep -q 'Supports Wake-on'; then
        if ethtool -s "$iface" wol g 2>/dev/null; then
            echo "home-player-wol: armed magic-packet WoL on $iface"
            armed_any=1
        else
            echo "home-player-wol: failed to arm WoL on $iface" >&2
        fi
    fi
done

[ "$armed_any" -eq 1 ] || echo "home-player-wol: no WoL-capable wired interface found" >&2
exit 0
