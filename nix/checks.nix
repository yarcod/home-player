# Flake checks. Lives here rather than in flake.nix so that flake.nix stays
# outputs-only and every piece of logic is in nix/ (spec §5).
#
# Called as `import ./nix/checks.nix { inherit self nixpkgs pkgs; }`.
{
  self,
  nixpkgs,
  pkgs,
}:
{
  # The test suites, kept out of the packages the TV deploys so that a deploy
  # never waits on them. `nix flake check` still runs both.
  #
  # pytest, against the very derivation that ships, with tests/ added back to
  # its source.
  backend-tests = pkgs.home-player-backend.overridePythonAttrs (_: {
    pname = "home-player-backend-tests";
    src = pkgs.lib.fileset.toSource {
      root = ../backend;
      fileset = pkgs.lib.fileset.unions [
        ../backend/home_player
        ../backend/pyproject.toml
        ../backend/tests
      ];
    };
    doCheck = true;
  });

  # `cargo test` for the shell, reusing the shell's dependency artifacts.
  shell-tests = pkgs.home-player-shell.tests;

  # Proves the NixOS module evaluates without needing a real host to deploy to.
  #
  # The settings deliberately bind the backend to loopback: it has no
  # authentication on any route, so `0.0.0.0` must never be what an example
  # teaches. openFirewall stays on so the option path is still exercised.
  nixos-module =
    (nixpkgs.lib.nixosSystem {
      inherit (pkgs.stdenv.hostPlatform) system;
      modules = [
        self.nixosModules.default
        {
          boot.loader.grub.enable = false;
          fileSystems."/" = {
            device = "/dev/null";
            fsType = "ext4";
          };
          system.stateVersion = "25.05";
          services.home-player = {
            enable = true;
            openFirewall = true;
            settings.backend = {
              host = "127.0.0.1";
              port = 9600;
            };
            web.enable = true;
            wakeOnLan.enable = true;
            remote.wakeUsbIds = [ "1d57:ad02" ];
            cec.device = "/dev/cec0";
            voice.enable = true;
          };
        }
      ];
    }).config.system.build.toplevel;

  # Proves the home-manager module's option tree evaluates *and* still matches
  # its expected shape. home-manager is not a flake input, so this evaluates
  # the module function directly against a stub instead of building a real
  # home-manager configuration. Forcing only `.options` (never `.config`) is
  # what makes the empty `config = { }` stub safe here.
  #
  # The `assert` makes a renamed/typo'd leaf option (e.g. `package` ->
  # `packcage`) a hard eval failure instead of a silently-passing build —
  # `builtins.attrNames` alone only forces the *keys* of the options attrset,
  # not the `mkOption { ... }` bodies underneath them, so it would not have
  # caught that on its own. Passing `shellPackage` and `backendPackage` as
  # derivation attrs forces the two `package.default` thunks
  # (`flakePkgs.shell` / `flakePkgs.backend`), so a broken default is caught
  # too.
  home-manager-module =
    let
      m = self.homeModules.default {
        inherit pkgs;
        config = { };
        lib = pkgs.lib;
      };
      optionNames = builtins.attrNames m.options.services.home-player-shell;
      expectedOptionNames = [
        "backend"
        "configureKde"
        "enable"
        "extraEnvironment"
        "moonlight"
        "package"
      ];
    in
    assert optionNames == expectedOptionNames;
    pkgs.runCommand "home-player-hm-module-eval"
      {
        shellPackage = m.options.services.home-player-shell.package.default;
        backendPackage = m.options.services.home-player-shell.backend.package.default;
      }
      ''
        echo ${pkgs.lib.escapeShellArg (builtins.toJSON optionNames)} > $out
      '';

  # Proves the Moonlight wrapper adds the kiosk's preferences to `stream`, and
  # only to `stream`: `pair` must reach Moonlight exactly as the shell built it.
  # A stand-in that prints its argv replaces the real binary, so this needs no
  # display and no host.
  moonlight-wrapper =
    let
      fake = pkgs.writeShellScriptBin "moonlight" ''printf '%s\n' "$@"'';
      wrapped = pkgs.home-player-moonlight.override {
        package = fake // {
          meta.mainProgram = "moonlight";
        };
        settings = {
          fps = 60;
          hdr = true;
          keep-awake = null;
        };
      };
    in
    pkgs.runCommand "home-player-moonlight-wrapper" { } ''
      set -eu
      stream=$(${wrapped}/bin/moonlight stream gaming "Elden Ring")
      echo "$stream" | grep -qx 'Elden Ring'
      echo "$stream" | grep -qx -- '--display-mode'
      echo "$stream" | grep -qx '1920x1080'
      echo "$stream" | grep -qx '34000'
      echo "$stream" | grep -qx 'fullscreen'
      echo "$stream" | grep -qx -- '--no-mute-on-focus-loss'
      echo "$stream" | grep -qx -- '--hdr'
      echo "$stream" | grep -qx '60'
      ! echo "$stream" | grep -q -- 'keep-awake'
      [ "$(echo "$stream" | head -n3)" = "$(printf 'stream\ngaming\nElden Ring')" ]

      pair=$(${wrapped}/bin/moonlight pair 192.168.1.172 --pin 0421)
      [ "$pair" = "$(printf 'pair\n192.168.1.172\n--pin\n0421')" ]
      touch $out
    '';
}
