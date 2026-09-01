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
  # `just run` shells out to both of these; without them the recipe only works
  # because Ubuntu's /usr/bin leaks into this impure shell.
  curl,
  xdg-utils,
  # Tauri shell system libraries
  glib-networking,
  gtk3,
  libsoup_3,
  openssl,
  pkg-config,
  systemdLibs,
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
    # libudev, for `cargo build --features cec`: libcec-sys links against it,
    # and it is the library the deleted shell/src-tauri/.cargo/config.toml hack
    # existed to point at. nixpkgs ships libudev.pc in systemdLibs' dev output.
    systemdLibs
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
    curl
    xdg-utils
    pkg-config
  ];

  # buildInputs, not packages: that is what lets pkg-config's setup hook build
  # PKG_CONFIG_PATH from each library's dev output itself, instead of a
  # hand-rolled search path that has to be kept in step with guiLibs.
  buildInputs = guiLibs;

  # `just test-web` needs a driver; there is none on PATH otherwise, and the
  # documented workaround (nix build --out-link geckodriver) is easy to get
  # wrong in a way that gets the binary garbage-collected mid-session.
  GECKODRIVER = "${geckodriver}/bin/geckodriver";

  # Lets `cargo build` in shell/src-tauri find the shared objects at run time
  # without a machine-specific .cargo/config.toml. See shell/README.md.
  shellHook = ''
    export LD_LIBRARY_PATH="${lib.makeLibraryPath guiLibs}:$LD_LIBRARY_PATH"
  '';
}
