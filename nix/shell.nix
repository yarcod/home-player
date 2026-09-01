{
  glib-networking,
  gtk3,
  home-player-web,
  lib,
  libsoup_3,
  makeWrapper,
  openssl,
  pkg-config,
  rustPlatform,
  webkitgtk_4_1,
  withCec ? false,
  libcec,
}:
rustPlatform.buildRustPackage {
  pname = "home-player-shell";
  version = "0.1.0";

  # tauri.conf.json's frontendDist is "../../web/dist", relative to
  # shell/src-tauri — so the source root has to be the repo root, with web/dist
  # materialised below.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = ../shell;
  };

  cargoRoot = "shell/src-tauri";
  buildAndTestSubdir = "shell/src-tauri";
  cargoLock = {
    lockFile = ../shell/src-tauri/Cargo.lock;
  };

  postPatch = ''
    mkdir -p web
    cp -r ${home-player-web} web/dist
    chmod -R u+w web/dist
  '';

  nativeBuildInputs = [
    makeWrapper
    pkg-config
  ];

  buildInputs = [
    glib-networking
    gtk3
    libsoup_3
    openssl
    webkitgtk_4_1
  ]
  ++ lib.optional withCec libcec;

  buildFeatures = lib.optional withCec "cec";

  # Bake in what systemd/home-player-shell.service sets by hand, so whoever
  # installs this does not have to know about them.
  postInstall = ''
    wrapProgram $out/bin/home-player-shell \
      --set-default GDK_BACKEND "wayland,x11" \
      --set-default WEBKIT_DISABLE_COMPOSITING_MODE "1" \
      --prefix GIO_EXTRA_MODULES : "${glib-networking}/lib/gio/modules"
  '';

  meta = {
    description = "Home Player TV kiosk shell (Tauri)";
    mainProgram = "home-player-shell";
    platforms = lib.platforms.linux;
  };
}
