{
  callPackage,
  craneLib,
  lib,
  lld,
}:
let
  wasm-bindgen-cli = callPackage ./wasm-bindgen-cli.nix { };

  commonArgs = {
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
    # Build from web/ inside that tree. Cargo, Trunk and crane's hooks (the
    # Cargo.lock copy, the inherited target/) all work relative to the current
    # directory, and ../locales still resolves for build.rs.
    sourceRoot = "source/web";
    cargoLock = ../web/Cargo.lock;

    strictDeps = true;
    # Without this cargo builds the dependencies for the host, and Trunk's
    # wasm32 build would find nothing of them to reuse.
    CARGO_BUILD_TARGET = "wasm32-unknown-unknown";

    nativeBuildInputs = [
      # nixpkgs' rustc does not bundle the self-contained rust-lld, so the
      # wasm32-unknown-unknown target needs a system `lld` to link the cdylib.
      lld
    ];
  };

  # Every dependency, compiled for wasm32 once per Cargo.lock/Cargo.toml.
  # crane builds it from a dummy source: the Cargo.toml (stripped to what
  # affects dependencies, with build.rs swapped for a stub) and Cargo.lock,
  # nothing else. So an edit to src/, styles/, build.rs or locales/ never
  # invalidates it.
  #
  # No tests here (doCheck = false): `cargo test` cannot run wasm32 code in the
  # sandbox. The wasm test suite is wasm-bindgen-test driving a real browser
  # through geckodriver, which needs a display, so it stays a `just test-web`
  # job in the dev shell.
  #
  # cargoCheckCommand: by default crane runs `cargo check` before `cargo
  # build`, to cache artifacts for clippy. Nothing here runs clippy, and a
  # release build cannot reuse check metadata, so that would only double the
  # time it takes to rebuild this after a Cargo.lock change.
  cargoArtifacts = craneLib.buildDepsOnly (
    commonArgs
    // {
      doCheck = false;
      cargoCheckCommand = "true";
    }
  );
in
craneLib.buildTrunkPackage (
  commonArgs
  // {
    inherit cargoArtifacts wasm-bindgen-cli;

    # buildTrunkPackage already brings trunk, dart-sass (index.html declares
    # `rel="scss"`, so Trunk needs a Sass compiler) and binaryen (`wasm-opt`
    # for the release optimisation pass), and sets TRUNK_SKIP_VERSION_CHECK so
    # Trunk does not phone home for a newer release. `--offline` is the sibling
    # guard: it stops Trunk downloading its own wasm-bindgen/sass toolchain into
    # $HOME and makes it use what is on PATH instead.
    trunkExtraBuildArgs = "--offline --dist dist";

    # $out IS the dist tree (buildTrunkPackage copies dist/ to $out), so it can
    # be an nginx root and a Tauri frontendDist without either consumer knowing
    # about an intermediate directory.

    doCheck = false;

    passthru = { inherit cargoArtifacts; };

    meta = {
      description = "Home Player Leptos web UI, built to static wasm";
      platforms = lib.platforms.linux;
    };
  }
)
