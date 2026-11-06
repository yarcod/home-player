# TV box power & control

The Home Player TV box (custom Intel hardware) has no CEC on its HDMI port, but
Intel's DisplayPort output tunnels CEC, and the kernel offers it as
`/dev/cec0`. Where that reaches the TV, set `services.home-player.cec.device`
(NixOS) or a `cec: {device: /dev/cec0}` section in the backend config: the
backend then turns the TV on (Image View On, then Active Source so the TV
shows the box) and off (Standby) with `cec-ctl`, and only asks Home Assistant
when CEC fails. Without it, TV power goes through Home Assistant alone, as
below. Navigation comes from input devices the box reads directly.

The shell decides when the TV should come on: never by itself on a wake, but
on the first key a person presses while the TV is believed off, whether that
key woke the box or came later (a Wake-on-LAN or night-update wake leaves the
TV dark until someone touches the remote). Where CEC is set up the shell
first asks the TV (`GET /home-assistant/tv`, at most a second) and leaves a TV
that is already on alone. A short press of Power turns the TV off and puts the
box to sleep, unless the TV says it is in standby, when it turns the TV on;
holding it opens the power menu.

## Control / navigation (no work needed)

CEC remote passthrough is replaced by two inputs that already work:

- **Gamepad** — the shell's `evdev` reader (filters by `BTN_SOUTH`) forwards
  D-pad / face-button presses into the UI.
- **HID remote / keyboard** — an air mouse that enumerates as a USB keyboard +
  mouse. Navigation keys go **directly to the web UI** (`web/src/input.rs`);
  Home, ≡, Power and the volume keys are also read by the shell from evdev so
  they work over games, and need KDE to let go of them. The full button map
  and setup is in `shell/README.md` → *Remote buttons*.

> If you later want the **TV's own remote** to drive it, add a Pulse-Eight
> USB-CEC adapter — the shell's `libcec` reader already supports it; build the
> kiosk with `--features cec`. That's the only path that needs the CEC code.

## Power: Wake-on-LAN + Home Assistant

The box **suspends** when not in use and is **woken by a magic packet**. Home
Assistant drives both directions, paired with turning the TV on/off (and
switching its HDMI input) via the TV's own integration.

### 1. Enable WoL in the BIOS/UEFI
Enable the board's wake-from-LAN option (names vary): *"Wake on LAN"*,
*"Power On by PCI-E / Onboard LAN"*, and disable *"ErP / Deep Sleep (S5)"* if
present (it can cut NIC standby power so the magic packet never arrives). Wake
from **S3 (suspend)** is the most reliable; wake from full power-off (S5) needs
explicit BIOS support.

### 2. Arm WoL on the OS (persist across reboots)
**NetworkManager (Ubuntu desktop default) — one-liner, persistent:**
```bash
nmcli -g NAME,TYPE connection show --active        # find the wired connection
nmcli connection modify "<wired-connection>" 802-3-ethernet.wake-on-lan magic
```
**Or the bundled systemd unit (networkd / non-NM hosts):**
```bash
sudo install -m755 scripts/arm-wol.sh /usr/local/bin/home-player-arm-wol
sudo cp systemd/home-player-wol.service /etc/systemd/system/
sudo systemctl enable --now home-player-wol.service
```
**Verify:**
```bash
ethtool <iface> | grep 'Wake-on'      # want:  Wake-on: g
ip link show <iface>                   # note the MAC (link/ether) for HA
```

### 3. Let Home Assistant suspend the box (TV off → sleep)
The box can't be woken while running, so HA suspends it over SSH. Allow the HA
user to suspend without a password (polkit drop-in on the box):
```
# /etc/polkit-1/rules.d/50-homeplayer-suspend.rules
polkit.addRule(function(action, subject) {
  if (action.id == "org.freedesktop.login1.suspend" && subject.user == "<box-user>")
    return polkit.Result.YES;
});
```
Then `loginctl suspend` (or `systemctl suspend`) run over SSH from HA suspends it.

### 4. Home Assistant config
```yaml
# configuration.yaml
wake_on_lan:

switch:
  - platform: wake_on_lan
    name: Home Player box
    mac: "AA:BB:CC:DD:EE:FF"          # the box NIC MAC from step 2
    host: 10.0.0.42                    # box LAN IP (for is-on ping)
    turn_off:
      service: shell_command.suspend_player_box

shell_command:
  suspend_player_box: "ssh -i /config/.ssh/id_box <box-user>@10.0.0.42 loginctl suspend"

automation:
  - alias: "TV on → wake box + select input"
    trigger: { platform: state, entity_id: media_player.living_room_tv, to: "on" }
    action:
      - service: switch.turn_on
        target: { entity_id: switch.home_player_box }
      - service: media_player.select_source         # switch TV to the box's HDMI
        target: { entity_id: media_player.living_room_tv }
        data: { source: "HDMI 2" }
  - alias: "TV off → suspend box"
    trigger: { platform: state, entity_id: media_player.living_room_tv, to: "off" }
    action:
      - service: switch.turn_off
        target: { entity_id: switch.home_player_box }
```
The same WoL "wake" can be triggered from a Flic/Zigbee button or the phone HA
app — anything that flips the `switch.home_player_box`.

### 5. Let the homescreen talk to Home Assistant (optional)
The backend can drive the TV and receiver through HA too, and show a small
"Home Assistant" section of tagged entities. Add to the backend's
`~/.config/home-player/config.yaml`:
```yaml
home_assistant:
  url: http://homeassistant.local:8123
  token: ${env:HA_TOKEN}            # HA profile → Security → long-lived access token
  tv: media_player.living_room_tv   # optional: enables POST /home-assistant/tv/{on,off}
  receiver: media_player.receiver   # optional: enables POST /home-assistant/receiver/volume
  label: home_player                # entities carrying this HA label are shown (default)
  entities: []                      # optional explicit list; when non-empty it wins over label
```
Leave the key out and the section says Home Assistant isn't connected. To choose what appears, give
entities the `home_player` label in HA (Settings → Labels) — no backend
restart needed. Lights, switches, fans, covers, scenes, scripts, buttons, locks,
media players and automations are pressable; sensors are shown read-only.

## Suspend / resume behavior

The backend and kiosk are **user systemd services**; suspend does not stop them,
so they keep running across an S3 cycle. On resume:
- the kiosk WebView reconnects to the backend (WebSocket, falling back to
  polling) and re-fetches `/rows`;
- the display wakes from DPMS on the first input event.

If a particular panel doesn't repaint on resume, drop in this hook to nudge the
kiosk after wake:
```bash
# /usr/lib/systemd/system-sleep/home-player-resume  (chmod +x)
#!/bin/sh
[ "$1" = post ] && systemctl --user -M <box-user>@ try-restart home-player-shell.service
exit 0
```

## Summary
- **Input:** gamepad + air mouse remote (see `shell/README.md` for its setup).
- **Remote Power key:** Home Player's power menu → Sleep turns the TV off via
  HA and suspends; the dongle wakes the box, which turns the TV back on.
- **Wake:** BIOS WoL → OS WoL-arm → HA `wake_on_lan` switch (TV-on automation).
- **Sleep:** HA SSH `loginctl suspend` (TV-off automation).
- **TV power/input:** the TV's own HA integration (paired in the automations).
- **CEC:** not used; the `libcec` code stays for an optional USB-CEC adapter.
