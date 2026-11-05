# Launch spikes: when an app is ready, and keeping it hidden until then

Date: 2026-11-06. Environment: the NixOS VM built from the real terranse roles
(android, video, desktop = Plasma 6, home-player), terranse `main` (9878460) and
home-player `feat/launch-transitions`. 1280x800, virtio-gpu, no streaming, no
gpu-manager. Moonlight only against 192.0.2.1.

Apps: SVT Play (`se.svt.android.svtplay/se.svt.svtplay.ui.mobile.MainActivity`)
and Aurora (`com.aurora.store/.ComposeActivity`), both installed.

Frames were grabbed from the VM's VNC at about 8 frames a second (a small RFB
client on the host). `spectacle -b -n -o` takes about 3.5 s per shot in the VM,
far too slow for this. The VM clock is about 0.6–0.8 s behind the host, and
timings below are converted to one clock.

## Summary

| Spike | Result | Use this |
|---|---|---|
| S1a | `am start -W` returns after the app's own first frame (`TotalTime` 0.9–2.1 s cold). Polling `dumpsys` isn't needed. | `am start -W` in the root handler, answer on the socket when it returns |
| S1b | First drawn is Android's splash screen in the app's colour (near-black for both apps), then the app's own dark first frame. Never pure black. | Kiosk goes to black, then an instant reveal. No cross-window fade needed. |
| S1c | `~kiosk/.local/share/waydroid/data/icons/<package>.png`, 81x81, `0666`. The backend's user **cannot** read them. | Serve them from the kiosk-side shell, or copy them out (see S1c) |
| S2a | **Fails.** `keepAbove` on the kiosk doesn't hold: the new window is activated (`fsplevel 0`) and an active fullscreen window outranks keep-above. | — |
| S2b | **Fails** the same way for Moonlight. | — |
| S2c | **Works** for both. A KWin script holds new `waydroid.*` and Moonlight windows at `opacity = 0` and hands focus back to the kiosk. A global shortcut invoked over D-Bus reveals them. | The hold script below |

## S1a: the Android "drawn" signal

Command, as root in the VM, with a poller running inside Android at the same time
(`dumpsys window windows` in a loop, about every 200 ms, as each dump takes about
100 ms):

```sh
waydroid shell -- am start -W --windowingMode 1 -n se.svt.android.svtplay/se.svt.svtplay.ui.mobile.MainActivity
```

Output (one cold run):

```
Status: ok
LaunchState: COLD
Activity: se.svt.android.svtplay/se.svt.svtplay.ui.mobile.MainActivity
TotalTime: 1538
WaitTime: 1539
Complete
```

Window states from the poller, counted from just before `waydroid shell` was
called. The first window is Android's splash screen (the starting window), the
second the activity itself:

```
SVT Play, cold
+1.19 SplashScreen=HAS_DRAWN
+1.95 SplashScreen=HAS_DRAWN  MainActivity=NO_SURFACE
+2.63 SplashScreen=HAS_DRAWN  MainActivity=HAS_DRAWN
+2.84 am start -W returned
+3.17 SplashScreen EXITING     MainActivity=HAS_DRAWN
+3.42                          MainActivity=HAS_DRAWN

Aurora, cold (TotalTime 1102)
+1.00 SplashScreen=HAS_DRAWN
+1.64 SplashScreen=HAS_DRAWN  ComposeActivity=NO_SURFACE
+1.92 SplashScreen=HAS_DRAWN  ComposeActivity=HAS_DRAWN
+2.18 am start -W returned
+2.31 SplashScreen EXITING
```

Across runs: SVT Play `TotalTime` 939, 1538, 1601 (warm), 2068 ms; Aurora 1102 ms.
Bringing SVT Play back from the background: `LaunchState: HOT`, `TotalTime: 137`,
and the line `Warning: Activity not started, its current task has been brought
to the front`, still with `Status: ok`.

**Decision:** use `am start -W`. It returns 0.1–0.3 s after the activity's window
reaches `HAS_DRAWN`, so after the splash and after the app's own first frame.
`HAS_DRAWN` / `isReadyForDisplay()=true` on the splash comes about 1–1.5 s earlier
and only means Android's splash is up. Polling `dumpsys` adds nothing.

What `am start -W` doesn't know is when the app's data has loaded. At return,
SVT Play shows grey skeleton placeholders and its images fill in 0.5–1.5 s later.
Aurora shows "Verifying session", then skeletons, with content about 3 s later.
That's the app's own loading screen, which is acceptable to reveal.

Things to know for the handler:

- **`waydroid shell` costs about 0.95 s per call** in the VM. Today's handler makes
  about six calls (boot check, resolve, setprop, settings, am start), and a
  request takes 3.8–4.7 s. Putting the Android-side commands into one
  `waydroid shell -- sh -c '…'` cut press to `am start -W` return to 2.6 s for a
  cold SVT Play.
- `waydroid shell` exits 0 even when `am start` fails
  (`Error type 3 … does not exist.`), so read the output and require `Status: ok`.
- Wrap it in `timeout`: `am start -W` waits for the draw.
- **The client side must wait for the answer.** `android-launch` pipes into
  `socat - UNIX-CONNECT:/run/android-launch.sock`. socat's default `-t 0.5` closes
  0.5 s after its input ends, so today's client returns after 0.53 s, whatever
  the handler does. With `socat -t 30 …` the client returned after 3.77 s, when
  the handler exited. Later tasks need `-t` above the handler's timeout.

Suggested handler tail (the decision the plan's Task for `android.nix` should
implement):

```sh
out=$(timeout 20 waydroid shell -- sh -c "setprop waydroid.active_apps home-player; \
  settings put global policy_control 'immersive.full=*'; \
  am start -W --windowingMode 1 -n $component")
case "$out" in *"Status: ok"*) echo ready ;; *) echo "failed"; exit 1 ;; esac
```

and the client: `printf '%s\n' "$pkg" | socat -t 30 - UNIX-CONNECT:/run/android-launch.sock`,
reading `ready` (or a failure) from the reply.

## S1b: the first frame

Frames from VNC, SVT Play cold, launched the way today's handler does it (no hold):

| From press | On screen |
|---|---|
| +2.8 s | SVT Play's splash window opens **as a smaller window that grows** (KWin's open animation), with the Plasma panel visible at the bottom for those frames |
| +3.2 s | Splash full screen: SVT logo on `#0b0c0d` |
| +4.6 s | App's first frame: dark skeleton (`#1c1917`), fading in from the splash |
| +5.8 s | Real content (hero art, rows) |

Aurora: splash = purple round icon on `#0c1516` (dark teal), then the app's
"Verifying session" page on the same colour, then skeletons, then content.

**Decision:** Android draws its splash first, in the app's colour. For both apps
that colour is near-black, never pure black and never content. As the reveal
waits for `am start -W`, what shows at reveal is already the app's own dark first
frame. In the end-to-end run below, the first frame after reveal was the
skeleton, with no splash and no black. So the kiosk commits to black and the
reveal is an instant cut. No fade across windows is needed. The open animation
and the panel flash happen while the window is hidden (S2c), so they're never seen.

A KWin opacity fade (`QTimer` ramp of `opacity` 0→1 over 300 ms) does work, but
activating the app drops the kiosk below the Plasma panel, so the panel shows
through during the fade. Don't fade in KWin. If a fade is wanted, the kiosk fades
its own last frame.

## S1c: icons

```
$ ls -la /home/kiosk/.local/share/waydroid/data/icons/
-rw-rw-rw- 1 kiosk 1000 3110 Nov  5 23:09 se.svt.android.svtplay.png
-rw-rw-rw- 1 kiosk 1000 3150 Nov  5 23:09 com.aurora.store.png
-rw-rw-rw- 1 kiosk 1000 3583 Nov  5 23:09 org.lineageos.jelly.png
…
$ namei -l …/se.svt.android.svtplay.png
drwx------ kiosk users kiosk          <- home is 0700
drwxr-xr-x kiosk users .local
drwxr-xr-x kiosk users share
drwxr-xr-x kiosk users waydroid
drwxrwx--x kiosk 1000  data
drwxrwxr-x kiosk 1000  icons
-rw-rw-rw- kiosk 1000  se.svt.android.svtplay.png
$ sudo -u home-player cat …/se.svt.android.svtplay.png
Permission denied
$ systemctl cat home-player-backend | grep -E 'User|Protect'
ProtectHome=true
ProtectSystem=strict
User=home-player
```

- Path: `/home/kiosk/.local/share/waydroid/data/icons/<package>.png`, the same path
  the `waydroid.<package>.desktop` files in `~/.local/share/applications` give as `Icon=`.
- Size: **81x81 PNG**, about 3 KB, rewritten at each Waydroid session start.
  That's small for a TV, so scale it up with care or show it small.
- Permissions: the backend runs as `home-player` with `ProtectHome=true`, and
  `/home/kiosk` is `0700`. **It cannot read them** (two independent blockers).
  The kiosk's app cards showed no icons in the VM, which fits this, but the cause
  wasn't traced.
- Options for later tasks: the shell (runs as `kiosk`) reads and serves them, or a
  kiosk user unit copies `icons/*.png` to a readable place (for example
  `/var/lib/home-player/android-icons`, group-readable by `home-player`) at session
  start. Loosening the home directory or `ProtectHome` is the wrong fix.

## S2a: kiosk kept above new windows

Set from a one-shot KWin script (no source change):

```js
workspace.windowList().forEach(function (w) {
  if (w.resourceClass == "home-player-shell") { w.keepAbove = true; workspace.activeWindow = w; } });
```

Then `android-launch se.svt.android.svtplay`. Window list 6 s later:

```
home-player-shell|Home Player|fs=true|active=false|above=true |layer=3|stack=2
waydroid.se.svt.android.svtplay|SVT Play|fs=true|active=true|above=false|layer=5|stack=3
```

The splash covered the kiosk 4.7 s after the request. **Fails.** The
`home-player-android` rule (`fsplevel 0`) lets the window take focus, and KWin
puts an *active fullscreen* window in a layer above keep-above windows. Remote
arrows and Enter would also go to the app, because the shell only reads Home,
Power, Menu, volume and right-click from evdev. Everything else follows Wayland focus.

## S2b: Moonlight

`moonlight stream 192.0.2.1 x` with the kiosk kept above. Moonlight's window
(`com.moonlight_stream.Moonlight`, caption `Moonlight`) appeared within 4 s,
`fs=true active=true`, above the kiosk. **Fails** the same way. A second Moonlight
window (the error dialog) came at about +36 s. In the VM Moonlight spends 10–18 s
probing decoders before it opens a window, which the real box won't.

## S2c: hold new windows invisible until told

Loaded once into KWin. Global shortcuts are the D-Bus entry points:

```js
var armed = false, held = [];
function kiosk() { return workspace.windowList().filter(function (w) {
    return w.resourceClass == "home-player-shell" && w.caption == "Home Player"; })[0]; }
function isTarget(w) { return /^waydroid\./.test(w.resourceClass) || /moonlight/i.test(w.resourceClass); }
workspace.windowAdded.connect(function (w) {
    if (!armed || !isTarget(w)) return;
    w.opacity = 0; held.push(w);
    var k = kiosk(); if (k) workspace.activeWindow = k;
});
workspace.windowActivated.connect(function (w) {
    if (w && held.indexOf(w) >= 0) { var k = kiosk(); if (k) workspace.activeWindow = k; }
});
registerShortcut("HomePlayerHold", "Home Player: hold launched windows", "", function () { armed = true; });
registerShortcut("HomePlayerReveal", "Home Player: reveal launched windows", "", function () {
    armed = false; var h = held; held = [];
    h.forEach(function (w) { w.opacity = 1; workspace.activeWindow = w; });
});
```

```sh
qdbus org.kde.kglobalaccel /component/kwin org.kde.kglobalaccel.Component.invokeShortcut HomePlayerHold
qdbus org.kde.kglobalaccel /component/kwin org.kde.kglobalaccel.Component.invokeShortcut HomePlayerReveal
```

Results:

- **SVT Play launched from the kiosk's own Apps page (Enter on the card):** held 5.9 s
  after the press. The window list while held:
  `Home Player active=true layer=5`, `SVT Play active=false layer=2`. No frame
  between press and reveal showed SVT Play: VNC saw no change at all for 9 s.
  **Remote input reached the kiosk:** Left moved the card focus from SVT Play to
  Aurora while held. After `HomePlayerReveal`, SVT Play was fullscreen, active and in front.
- **Kiosk hides itself instead:** after a passive reveal (opacity 1, no focus change),
  pressing the kiosk's own Desktop button (`window.hide()`) left
  `SVT Play fs=true active=true layer=5`, so hiding the kiosk reveals the app focused.
- **Moonlight:** held (`HOLD com.moonlight_stream.Moonlight`), kiosk stayed active and
  in front for 8 s, then the reveal put Moonlight in front, fullscreen and active,
  in one frame.
- **End to end, the proposed flow:** arm, one `waydroid shell` call ending in
  `am start -W` for a cold SVT Play, reveal on return. Press to return took 2.59 s,
  and the window was held from +1.4 s. The first frame after reveal was SVT Play's
  skeleton, with no splash, no black and no panel.

**Decision:** use S2c. Arm before launching, reveal on the ready signal
(`am start -W` for Android, `StreamEvent::Started` for Moonlight), while the kiosk's
last frame is black. Reveal with `opacity = 1` and activate in the same call. That
puts the app in front in one frame without the kiosk hiding first. The kiosk can
then hide, or simply stay underneath as it does today.

Gotchas for building it:

- Moonlight opens more than one window (main window, error dialogs, and on the real
  box its stream window). Stay armed until reveal and hold them all, then disarm.
- Arm only around a launch, and add a safety release. `QTimer` is available in KWin
  JS scripts (`new QTimer()`, `interval`, `timeout.connect`), so the script can
  reveal by itself after a timeout and never leave a window invisible.
- Ship it as a packaged KWin script that's enabled at login. Loading the same file
  again with `Scripting.loadScript` + `Script.run` while debugging sometimes didn't
  run it (no output) or left a half-dead copy whose shortcuts no longer fired.
  `org.kde.kwin.Scripting.start` ran a freshly loaded copy reliably, and a clean
  KWin had no trouble.
- **Pre-existing issue found in the VM:** after the Desktop button (`window.hide()`),
  the remote's Home sent the Android app home but did **not** bring the kiosk back.
  KWin had no Home Player window at all, and only restarting `home-player-shell`
  restored it. If the transition hides the kiosk to reveal, it inherits this. Revealing
  by activating the app (above) avoids hiding at all.

## Harness notes

- `pgrep -f '<pattern>'` from ssh/bash one-liners matches the calling shell's own
  command line and can kill it. Match qemu by `/proc/<pid>/cmdline` containing
  `-name androidvm`, and never `pkill -f 'moonlight stream'` from a command that
  contains that text.
- The VM's `socat` isn't on `PATH`. The client uses
  `/nix/store/…-socat-1.8.1.3/bin/socat` from the `android-launch` script.
