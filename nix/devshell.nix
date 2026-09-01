{
  callPackage,
  lib,
  mkShell,
  # Python
  python313,
  uv,
  # Rust
  cargo,
  clippy,
  rust-analyzer,
  rustc,
  rustfmt,
  # Web
  binaryen,
  dart-sass,
  trunk,
  # Test + task running
  geckodriver,
  just,
  # Tauri shell system libraries
  glib-networking,
  gtk3,
  libsoup_3,
  openssl,
  pkg-config,
  webkitgtk_4_1,
}:
let
  wasm-bindgen-cli = callPackage ./wasm-bindgen-cli.nix { };
  guiLibs = [
    glib-networking
    gtk3
    libsoup_3
    openssl
    webkitgtk_4_1
  ];
in
mkShell {
  packages = [
    python313
    uv
    cargo
    clippy
    rust-analyzer
    rustc
    rustfmt
    binaryen
    dart-sass
    trunk
    wasm-bindgen-cli
    geckodriver
    just
    pkg-config
  ]
  ++ guiLibs;

  # `just test-web` needs a driver; there is none on PATH otherwise, and the
  # documented workaround (nix build --out-link geckodriver) is easy to get
  # wrong in a way that gets the binary garbage-collected mid-session.
  GECKODRIVER = "${geckodriver}/bin/geckodriver";

  # Lets `cargo build` in shell/src-tauri resolve webkitgtk and friends without
  # a machine-specific .cargo/config.toml. See shell/README.md.
  shellHook = ''
    export PKG_CONFIG_PATH="${lib.makeSearchPathOutput "dev" "lib/pkgconfig" guiLibs}:$PKG_CONFIG_PATH"
    export LD_LIBRARY_PATH="${lib.makeLibraryPath guiLibs}:$LD_LIBRARY_PATH"
  '';
}
