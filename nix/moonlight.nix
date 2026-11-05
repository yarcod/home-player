# Moonlight as the kiosk runs it: upstream moonlight-qt behind a thin
# `moonlight` wrapper that adds the TV's streaming preferences to every
# `moonlight stream …` call.
#
# Why flags rather than Moonlight.conf: Moonlight keeps its preferences and its
# pairing state (host ids, server certificates, the client key) in the same
# QSettings file, ~/.config/Moonlight Game Streaming Project/Moonlight.conf.
# A file owned by Nix would be read-only and break `moonlight pair`; a file
# patched on activation would race the app rewriting it. `stream` options are
# applied to the preferences object for that session only and never saved
# (StreamCommandLineParser::parse has no save() call), so passing them on each
# launch configures the stream without ever touching the pairing state.
#
# Why upstream and not a fork: the shell depends on the `stream`/`pair --pin`
# CLI and on two log lines (bridge/stream.rs) that upstream prints, and the
# spikes in docs/superpowers/specs/2026-11-02-games-just-work-spikes.md were
# measured against it. Forks such as Moonlight V+ (qiin2333/moonlight-qt) add
# adaptive bitrate, mic passthrough and clipboard sync, but only against the
# matching Sunshine fork on the host, and none is in nixpkgs. `package` takes
# any moonlight-qt-compatible build should the host ever move.
{
  lib,
  moonlight-qt,
  writeShellApplication,
  symlinkJoin,
  package ? moonlight-qt,
  # Moonlight's own `stream` option names, without the leading `--`:
  # true -> --name, false -> --no-name, string/int -> --name value,
  # null -> leave Moonlight's saved preference alone. Merged over the defaults
  # below. See `moonlight stream --help` for the full list.
  settings ? { },
}:
let
  # Only what a TV kiosk needs to differ from Moonlight's own defaults.
  defaultSettings = {
    # Moonlight only detects the display in its settings page, which the kiosk
    # never opens: from the command line it would stream 720p at about 10 Mbps.
    # These match the gaming VM's 1080p60 virtual display and Sunshine's tuning.
    resolution = "1920x1080";
    fps = 60;
    bitrate = 34000;
    # Sunshine's 34 Mbps budget is tuned around HEVC, and Intel iGPUs since
    # 7th gen decode it in hardware, while auto could settle on H.264.
    video-codec = "HEVC";
    # The shell hides its window while a stream is up; anything but fullscreen
    # leaves the desktop showing around the game.
    display-mode = "fullscreen";
    # Opening the in-game or power menu puts the overlay window in front of
    # Moonlight. Muting on that focus change would silence the game under it.
    mute-on-focus-loss = false;
    # A controller-only session has no keyboard or mouse input to stop the
    # box blanking or sleeping mid-game.
    keep-awake = true;
    # TVs show judder long before they show the extra frame of latency.
    frame-pacing = true;
    # Alt+Tab, Super and friends belong to the game while it is fullscreen,
    # not to Plasma behind it. The remote's Home/≡/Power keys are read from
    # evdev by the shell and are unaffected.
    capture-system-keys = "fullscreen";
  };

  streamArgs = lib.concatLists (
    lib.mapAttrsToList (
      name: value:
      if value == null then
        [ ]
      else if value == true then
        [ "--${name}" ]
      else if value == false then
        [ "--no-${name}" ]
      else
        [
          "--${name}"
          (toString value)
        ]
    ) (defaultSettings // settings)
  );

  wrapper = writeShellApplication {
    name = "moonlight";
    # No runtimeInputs: exec'ing the real binary by store path is the whole job,
    # and stdout must stay the real Moonlight's — the shell reads it for the
    # "stream started" lines.
    text = ''
      if [ "''${1-}" = stream ]; then
        exec ${lib.getExe package} "$@" ${lib.escapeShellArgs streamArgs}
      fi
      exec ${lib.getExe package} "$@"
    '';
  };
in
# symlinkJoin keeps the desktop entry, icons and the rest of the real package,
# with the wrapper's bin/moonlight taking precedence.
symlinkJoin {
  name = "home-player-moonlight-${package.version or "unknown"}";
  paths = [
    wrapper
    package
  ];
  passthru = {
    inherit package streamArgs defaultSettings;
  };
  meta = (package.meta or { }) // {
    mainProgram = "moonlight";
  };
}
