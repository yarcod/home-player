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
stdenv.mkDerivation (finalAttrs: {
  pname = "home-player-web";
  version = "0.1.0";

  src = lib.fileset.toSource {
    root = ../web;
    fileset = lib.fileset.unions [
      ../web/Cargo.lock
      ../web/Cargo.toml
      ../web/Trunk.toml
      ../web/index.html
      ../web/src
      ../web/styles
    ];
  };

  cargoDeps = rustPlatform.importCargoLock {
    lockFile = ../web/Cargo.lock;
  };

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

  # Trunk otherwise downloads its own toolchain into $HOME at build time, which
  # the sandbox has no network for. --offline makes it use what is on PATH.
  TRUNK_SKIP_VERSION_CHECK = "true";

  buildPhase = ''
    runHook preBuild
    trunk build --release --offline --dist dist
    runHook postBuild
  '';

  # $out IS the dist tree, so it can be an nginx root and a Tauri frontendDist
  # without either consumer knowing about an intermediate directory.
  installPhase = ''
    runHook preInstall
    cp -r dist $out
    runHook postInstall
  '';

  meta = {
    description = "Home Player Leptos web UI, built to static wasm";
    platforms = lib.platforms.linux;
  };
})
