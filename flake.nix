{
  description = "Home Player — TV homescreen backend, web UI, and kiosk shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      pkgsFor =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ self.overlays.default ];
        };
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f (pkgsFor system));
    in
    {
      overlays.default = final: _prev: {
        home-player-backend = final.callPackage ./nix/backend.nix { };
        home-player-web = final.callPackage ./nix/web.nix { };
        home-player-shell = final.callPackage ./nix/shell.nix { };
      };

      packages = forAllSystems (pkgs: {
        backend = pkgs.home-player-backend;
        web = pkgs.home-player-web;
        shell = pkgs.home-player-shell;
        default = pkgs.home-player-backend;
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.callPackage ./nix/devshell.nix { };
      });

      checks = forAllSystems (pkgs: {
        # Proves the modules evaluate without needing a real host to deploy to.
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
                    host = "0.0.0.0";
                    port = 9600;
                  };
                  web.enable = true;
                  wakeOnLan.enable = true;
                };
              }
            ];
          }).config.system.build.toplevel;

        # Proves the home-manager module's option tree evaluates *and* still
        # matches its expected shape. home-manager is not a flake input, so
        # this evaluates the module function directly against a stub instead
        # of building a real home-manager configuration. Forcing only
        # `.options` (never `.config`) is what makes the empty `config = { }`
        # stub safe here.
        #
        # The `assert` makes a renamed/typo'd leaf option (e.g. `package` ->
        # `packcage`) a hard eval failure instead of a silently-passing build
        # — `builtins.attrNames` alone only forces the *keys* of the options
        # attrset, not the `mkOption { ... }` bodies underneath them, so it
        # would not have caught that on its own. Passing `shellPackage` and
        # `backendPackage` as derivation attrs forces the two `package.default`
        # thunks (`flakePkgs.shell` / `flakePkgs.backend`), so a broken
        # default is caught too.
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
              "enable"
              "extraEnvironment"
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
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);

      nixosModules.default = import ./nix/modules/nixos.nix self;
      homeModules.default = import ./nix/modules/home-manager.nix self;
    };
}
