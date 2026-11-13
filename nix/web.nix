{
  binaryen,
  callPackage,
  cargo,
  dart-sass,
  lib,
  lld,
  rustc,
  rustPlatform,
  stdenv,
  trunk,
}:
let
  wasm-bindgen-cli = callPackage ./wasm-bindgen-cli.nix { };
in
stdenv.mkDerivation {
  pname = "home-player-web";
  version = "0.1.0";

  src = lib.fileset.toSource {
    # The repo root, because web/build.rs reads the translations in ../locales.
    root = ../.;
    fileset = lib.fileset.unions [
      ../locales
      ../web/build.rs
      ../web/Cargo.lock
      ../web/Cargo.toml
      ../web/Trunk.toml
      ../web/assets
      ../web/index.html
      ../web/src
      ../web/styles
    ];
  };

  cargoDeps = rustPlatform.importCargoLock {
    lockFile = ../web/Cargo.lock;
  };
  cargoRoot = "web";

  nativeBuildInputs = [
    rustPlatform.cargoSetupHook
    cargo
    rustc
    trunk
    wasm-bindgen-cli
    # index.html declares `rel="scss"`, so Trunk needs a Sass compiler...
    dart-sass
    # ...and `wasm-opt` from binaryen for the release optimisation pass.
    binaryen
    # nixpkgs' rustc does not bundle the self-contained rust-lld, so the
    # wasm32-unknown-unknown target needs a system `lld` to link the cdylib.
    lld
  ];

  # Trunk otherwise phones home to check for a newer release, which the sandbox
  # has no network for. (Its sibling guard is `--offline` on the build command
  # below, which stops Trunk downloading its own wasm-bindgen/sass toolchain
  # into $HOME and makes it use what is on PATH instead.)
  TRUNK_SKIP_VERSION_CHECK = "true";

  buildPhase = ''
    runHook preBuild
    (cd web && trunk build --release --offline --dist dist)
    runHook postBuild
  '';

  # $out IS the dist tree, so it can be an nginx root and a Tauri frontendDist
  # without either consumer knowing about an intermediate directory.
  installPhase = ''
    runHook preInstall
    cp -r web/dist $out
    runHook postInstall
  '';

  # No checkPhase: unlike the backend derivation, which runs pytest in-build,
  # the wasm test suite is wasm-bindgen-test driving a real browser through
  # geckodriver. That needs a browser and a display, so it stays a `just
  # test-web` job in the dev shell.
  doCheck = false;

  meta = {
    description = "Home Player Leptos web UI, built to static wasm";
    platforms = lib.platforms.linux;
  };
}
