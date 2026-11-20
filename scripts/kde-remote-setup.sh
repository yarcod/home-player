#!/usr/bin/env bash
# Hand the remote's Power and volume keys to Home Player instead of KDE, let its
# windows come up over each other, and keep the TV from locking or going dark by
# itself. Idempotent; run as the kiosk user.
#
#   - Power: PowerDevil's power-button action becomes "Do nothing", and the
#     global Power Off shortcut is unbound, so the key opens Home Player's own
#     power menu rather than KDE's logout screen.
#   - Volume Up/Down/Mute: unbound from Plasma's audio volume, so they step the
#     receiver over the network instead of the box's own (unused) output.
#   - Play/Pause, Stop, Next, Previous and seeking: unbound from Plasma's media
#     controller, so they reach the app in front (an Android app, the player).
#   - The cursor is the homescreen's ring (the HomePlayer theme the Nix module
#     installs), so it keeps its look over Android apps and the screen's edges.
#   - The overlay window ("Home Player overlay") is kept above everything and
#     exempt from focus-stealing prevention, as it must come up over a
#     fullscreen game when the remote's ≡ or Power key is pressed.
#   - Android and Moonlight windows open fullscreen and in front. KWin otherwise
#     puts a new window behind the kiosk if the remote was just used, which is
#     always the case here, and Android apps would leave the panel showing.
#   - The homeplayerhold KWin script is enabled. While Home Player launches an
#     Android app or a game stream it keeps the new window invisible, with the
#     remote on Home Player, until Home Player reveals it. The Nix module
#     installs it; otherwise it is copied from scripts/kwin next to this file.
#   - No screen lock, dimming or automatic suspend. Nobody is at a keyboard to
#     unlock it, and sleeping is Home Player's power menu's job.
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

# --- media keys --------------------------------------------------------------------
# Plasma's media controller takes these for the whole desktop, so the app in
# front never sees them: the remote's Play/Pause did nothing in an Android app.
media() { "$kw" --file kglobalshortcutsrc --group mediacontrol --key "$1" "none,$2,$3"; }
media playpausemedia "Media Play" "Play/Pause media playback"
media pausemedia "Media Pause" "Pause media playback"
media stopmedia "Media Stop" "Stop media playback"
media nextmedia "Media Next" "Media playback next"
media previousmedia "Media Previous" "Media playback previous"
media seekforwardmedia "Media Fast Forward" "Media playback seek forward 5s"
media seekbackwardmedia "Media Rewind" "Media playback seek backward 5s"

# --- cursor ------------------------------------------------------------------------
# The homescreen's ring everywhere, where the Nix module installed it, at the
# size the homescreen draws it. Applied now if Plasma's tool is at hand,
# otherwise from the next login.
if [ -e "${XDG_DATA_HOME:-$HOME/.local/share}/icons/HomePlayer/index.theme" ]; then
  "$kw" --file kcminputrc --group Mouse --key cursorTheme HomePlayer
  "$kw" --file kcminputrc --group Mouse --key cursorSize 48
  if command -v plasma-apply-cursortheme >/dev/null; then
    plasma-apply-cursortheme --size 48 HomePlayer >/dev/null 2>&1 || true
  fi
fi

# --- idle --------------------------------------------------------------------------
"$kw" --file kscreenlockerrc --group Daemon --key Autolock false
"$kw" --file kscreenlockerrc --group Daemon --key LockOnResume false
"$kw" --file powerdevilrc --group AC --group Display --key DimDisplayWhenIdle false
"$kw" --file powerdevilrc --group AC --group Display --key TurnOffDisplayWhenIdle false
"$kw" --file powerdevilrc --group AC --group SuspendAndShutdown --key AutoSuspendAction 0

# --- window rules ------------------------------------------------------------------
add_rule() {
  local rule=$1 rules
  shift
  while [ $# -gt 0 ]; do
    "$kw" --file kwinrulesrc --group "$rule" --key "$1" "$2"
    shift 2
  done
  rules=$("$kr" --file kwinrulesrc --group General --key rules --default "")
  case ",$rules," in
    *",$rule,"*) ;;
    *) rules=${rules:+$rules,}$rule ;;
  esac
  "$kw" --file kwinrulesrc --group General --key rules "$rules"
  "$kw" --file kwinrulesrc --group General --key count "$(tr ',' '\n' <<<"$rules" | grep -c .)"
}

# titlematch and wmclassmatch: 1 is exact, 2 is substring. The rule kinds: 2 is force.
add_rule home-player-overlay \
  Description "Home Player overlay above everything" \
  title "Home Player overlay" titlematch 1 \
  above true aboverule 2 \
  fsplevel 0 fsplevelrule 2 \
  skiptaskbar true skiptaskbarrule 2
add_rule home-player-android \
  Description "Android apps fullscreen and in front" \
  wmclass "waydroid." wmclassmatch 2 \
  fullscreen true fullscreenrule 2 \
  fsplevel 0 fsplevelrule 2
add_rule home-player-moonlight \
  Description "Game streams fullscreen and in front" \
  wmclass "moonlight" wmclassmatch 2 \
  fullscreen true fullscreenrule 2 \
  fsplevel 0 fsplevelrule 2

# --- hold script -------------------------------------------------------------------
scripts=${XDG_DATA_HOME:-$HOME/.local/share}/kwin/scripts
bundled=$(dirname "$(readlink -f "$0")")/kwin/homeplayerhold
if [ ! -e "$scripts/homeplayerhold" ] && [ -d "$bundled" ]; then
  mkdir -p "$scripts"
  cp -r "$bundled" "$scripts/"
fi
"$kw" --file kwinrc --group Plugins --key homeplayerholdEnabled true

# Reload what can be reloaded now.
if command -v qdbus6 >/dev/null || command -v qdbus >/dev/null; then
  q=$(command -v qdbus6 || command -v qdbus)
  "$q" org.kde.KWin /KWin reconfigure >/dev/null 2>&1 || true
  # Loads enabled scripts that are not running yet; a running one is left be.
  "$q" org.kde.KWin /Scripting org.kde.kwin.Scripting.start >/dev/null 2>&1 || true
fi
echo "Done. Log out and back in for the Power and volume key changes to apply."
