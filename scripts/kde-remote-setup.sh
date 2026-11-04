#!/usr/bin/env bash
# Hand the remote's Power and volume keys to Home Player instead of KDE, and
# let its overlay window come up over games. Idempotent; run as the kiosk user.
#
#   - Power: PowerDevil's power-button action becomes "Do nothing", and the
#     global Power Off shortcut is unbound, so the key opens Home Player's own
#     power menu rather than KDE's logout screen.
#   - Volume Up/Down/Mute: unbound from Plasma's audio volume, so they step the
#     receiver over the network instead of the box's own (unused) output.
#   - The overlay window ("Home Player overlay") is kept above everything and
#     exempt from focus-stealing prevention, as it must come up over a
#     fullscreen game when the remote's ≡ or Power key is pressed.
#
# Shortcut changes take effect at the next login (or after restarting
# kglobalaccel); the window rule takes effect immediately.
set -euo pipefail

kw=$(command -v kwriteconfig6 || command -v kwriteconfig5 || true)
kr=$(command -v kreadconfig6 || command -v kreadconfig5 || true)
if [ -z "$kw" ] || [ -z "$kr" ]; then
  echo "kwriteconfig6/kreadconfig6 not found — is this a KDE Plasma session?" >&2
  exit 1
fi

# --- power key -------------------------------------------------------------------
for profile in AC Battery LowBattery; do
  "$kw" --file powerdevilrc --group "$profile" --group SuspendAndShutdown --key PowerButtonAction 0
done
"$kw" --file kglobalshortcutsrc --group org_kde_powerdevil --key PowerOff "none,Power Off,Power Off"
"$kw" --file kglobalshortcutsrc --group org_kde_powerdevil --key PowerDown "none,Power Down,Power Down"

# --- volume keys -----------------------------------------------------------------
# plasma-pa still registers its actions under kmix's name.
"$kw" --file kglobalshortcutsrc --group kmix --key increase_volume "none,Volume Up,Increase Volume"
"$kw" --file kglobalshortcutsrc --group kmix --key decrease_volume "none,Volume Down,Decrease Volume"
"$kw" --file kglobalshortcutsrc --group kmix --key mute "none,Volume Mute,Mute"
"$kw" --file kglobalshortcutsrc --group kmix --key increase_volume_small "none,Shift+Volume Up,Increase Volume by 1%"
"$kw" --file kglobalshortcutsrc --group kmix --key decrease_volume_small "none,Shift+Volume Down,Decrease Volume by 1%"

# --- overlay window rule ----------------------------------------------------------
rule=home-player-overlay
w() { "$kw" --file kwinrulesrc --group "$rule" --key "$1" "$2"; }
w Description "Home Player overlay above everything"
w title "Home Player overlay"
w titlematch 1          # exact
w above true
w aboverule 2           # force
w fsplevel 0            # no focus-stealing prevention
w fsplevelrule 2
w skiptaskbar true
w skiptaskbarrule 2
rules=$("$kr" --file kwinrulesrc --group General --key rules --default "")
case ",$rules," in
  *",$rule,"*) ;;
  *) rules=${rules:+$rules,}$rule ;;
esac
"$kw" --file kwinrulesrc --group General --key rules "$rules"
"$kw" --file kwinrulesrc --group General --key count "$(tr ',' '\n' <<<"$rules" | grep -c .)"

# Reload what can be reloaded now.
if command -v qdbus6 >/dev/null || command -v qdbus >/dev/null; then
  q=$(command -v qdbus6 || command -v qdbus)
  "$q" org.kde.KWin /KWin reconfigure >/dev/null 2>&1 || true
fi
echo "Done. Log out and back in for the Power and volume key changes to apply."
