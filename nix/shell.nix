{
  craneLib,
  dbus,
  glib-networking,
  gst_all_1,
  gtk3,
  home-player-web,
  kdePackages,
  lib,
  libsoup_3,
  home-player-moonlight,
  openssl,
  pkg-config,
  webkitgtk_4_1,
  withCec ? false,
  systemdLibs,
  wrapGAppsHook3,
}:
let
  # WebKitGTK plays <video> through GStreamer, not through anything it bundles.
  # Without these the webview comes up fine and then reports
  #   GStreamer element appsink not found. Please install it.
  # and every video silently fails — which for this app is the whole point.
  # appsink/appsrc live in -base; -good and -bad carry the demuxers, the H.264
  # decoder and the HLS/MPEG-TS handling Jellyfin actually streams. Each of
  # these ships a setup hook that appends to GST_PLUGIN_SYSTEM_PATH_1_0, which
  # wrapGAppsHook3 then bakes into the wrapper.
  gstPlugins = with gst_all_1; [
    gstreamer
    gst-plugins-base
    gst-plugins-good
    gst-plugins-bad
  ];

  commonArgs = {
    pname = "home-player-shell";
    version = "0.1.0";

    # tauri.conf.json's frontendDist is "../../web/dist", relative to
    # shell/src-tauri — so the source root has to be the repo root, with web/dist
    # materialised below (see withWebDist).
    #
    # The fileset is enumerated rather than a blanket `../shell`, because
    # lib.fileset does NOT honour .gitignore: a blanket copy would drag
    # shell/src-tauri/{target,gen}, shell/core/target and — worst — the untracked,
    # machine-specific shell/src-tauri/.cargo/config.toml into the store on any
    # machine where someone has run `cargo build`. shell/src-tauri/gen is written
    # by `tauri android/ios init` and is not read by the desktop build.
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        ../shell/core/Cargo.lock
        ../shell/core/Cargo.toml
        ../shell/core/src
        ../shell/src-tauri/Cargo.lock
        ../shell/src-tauri/Cargo.toml
        ../shell/src-tauri/build.rs
        ../shell/src-tauri/icons
        ../shell/src-tauri/src
        ../shell/src-tauri/tauri.conf.json
      ];
    };
    # Build from shell/src-tauri inside that tree: cargo and crane's hooks (the
    # Cargo.lock copy, the inherited target/) work relative to the current
    # directory, and ../core and ../../web/dist still resolve from there.
    sourceRoot = "source/shell/src-tauri";
    cargoLock = ../shell/src-tauri/Cargo.lock;

    strictDeps = true;

    nativeBuildInputs = [
      pkg-config
      # Not plain makeWrapper: GTK3 aborts via g_error when g_settings_new() hits
      # an uninstalled schema, and only the gapps hook assembles XDG_DATA_DIRS /
      # GSETTINGS_SCHEMA_DIR. On a keyboardless TV box that failure is only
      # debuggable over SSH, so pay for the hook up front.
      wrapGAppsHook3
    ];

    buildInputs = [
      glib-networking
      gtk3
      libsoup_3
      openssl
      webkitgtk_4_1
    ]
    ++ gstPlugins
    # withCec has no package of its own; the only route to a CEC build is the
    # overlay: pkgs.home-player-shell.override { withCec = true; }.
    #
    # libudev, the one system library libcec-sys links dynamically. It does NOT
    # want nixpkgs' libcec: its libcec.pc declares `Requires: p8-platform` and
    # nixpkgs has no p8-platform package, so that probe can never succeed.
    #
    # Caveat: `withCec = true` does not build in a pure Nix sandbox at all.
    # libcec-sys 9.0.3 resolves libcec by downloading a prebuilt static archive
    # from GitHub at build time, which the sandbox has no network for. The CEC
    # build works from `nix develop`, where the network is available — see
    # shell/README.md. This option is kept for that dev path and for a future
    # libcec-sys that can be satisfied offline.
    ++ lib.optional withCec systemdLibs;

    cargoExtraArgs = "--locked" + lib.optionalString withCec " --features cec";
  };

  # Every dependency (Tauri, webkit2gtk, gtk-rs, ...), compiled once per
  # Cargo.lock/Cargo.toml. crane builds it from a dummy source: the two
  # Cargo.tomls (stripped to what affects dependencies, with build.rs swapped
  # for a stub) and the lock file, nothing else. It deliberately does not see
  # home-player-web: the web dist only matters to the final crate, whose
  # tauri::generate_context! embeds it, so a web change re-runs only that
  # crate's compile and link.
  #
  # It shares commonArgs, buildInputs included, with the final build on
  # purpose: the -sys crates' build scripts track PKG_CONFIG_PATH and friends,
  # and any difference would make cargo rebuild them there anyway.
  #
  # No tests here or in the package: `cargo test` would compile everything a
  # second time on every deploy. They run as the shell-tests flake check.
  cargoArtifacts = craneLib.buildDepsOnly (
    commonArgs
    // {
      doCheck = false;
      # Skip crane's default `cargo check` pass (it caches for clippy, which
      # nothing here runs); see the same setting in nix/web.nix.
      cargoCheckCommand = "true";
      # The output is only target/; there is nothing to wrap.
      dontWrapGApps = true;
    }
  );

  # postUnpack runs before the cd into sourceRoot, and unpackPhase only makes
  # sourceRoot itself writable, so the repo root is opened up first. Store
  # paths are read-only and the Tauri build writes into the frontend dir, so
  # the copy has to be made writable too.
  withWebDist = {
    postUnpack = ''
      chmod u+w "$sourceRoot/../.."
      mkdir -p "$sourceRoot/../../web"
      cp -r ${home-player-web} "$sourceRoot/../../web/dist"
      chmod -R u+w "$sourceRoot/../../web/dist"
    '';
  };

  # `cargo test` for home-player-shell, reusing the dependency artifacts.
  # Exposed through passthru so nix/checks.nix can run it without the package
  # paying for it.
  tests = craneLib.cargoTest (
    commonArgs
    // withWebDist
    // {
      inherit cargoArtifacts;
      dontWrapGApps = true;
    }
  );
in
craneLib.buildPackage (
  commonArgs
  // withWebDist
  // {
    inherit cargoArtifacts;

    doCheck = false;

    # Bake in what systemd/home-player-shell.service sets by hand, so whoever
    # installs this does not have to know about them. These go through
    # gappsWrapperArgs rather than a second wrapProgram, so the gapps hook does
    # exactly one wrap. Keeping a hand-written wrapProgram alongside the hook
    # would wrap the wrapper, which is how argv[0] and $0 start lying.
    #
    # GIO_EXTRA_MODULES is kept explicit even though glib-networking's own setup
    # hook contributes the same entry: without it the webview's TLS fails
    # silently, and a duplicate entry in a `:`-list costs nothing.
    preFixup = ''
      gappsWrapperArgs+=(
        --set-default GDK_BACKEND "wayland,x11"
        # WebKit compositing is on (GPU-accelerated drawing) so the launch
        # transitions run on the graphics card. If the box is unstable (stutter,
        # black windows), set WEBKIT_DISABLE_COMPOSITING_MODE=1 and
        # HOMEPLAYER_MOTION=fades in the service environment (extraEnvironment).
        --set-default HOMEPLAYER_MOTION "full"
        --prefix GIO_EXTRA_MODULES : "${glib-networking}/lib/gio/modules"
        # The shell runs `moonlight` from PATH (falling back to the Flatpak), so
        # this is what decides which Moonlight streams, and with which
        # preferences. Swap it with .override { home-player-moonlight = …; }.
        --prefix PATH : "${lib.makeBinPath [ home-player-moonlight ]}"
        # dbus-send asks KWin's hold script to keep a new app's window back
        # until it is ready. Only a fallback: any session already has one.
        --suffix PATH : "${lib.makeBinPath [ dbus ]}"
        # kscreen-doctor switches the TV's refresh rate to match a film.
        --suffix PATH : "${lib.makeBinPath [ kdePackages.libkscreen ]}"
      )
    '';

    passthru = { inherit cargoArtifacts tests; };

    meta = {
      description = "Home Player TV kiosk shell (Tauri)";
      mainProgram = "home-player-shell";
      platforms = lib.platforms.linux;
    };
  }
)
