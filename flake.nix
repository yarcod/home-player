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
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);

      nixosModules.default = import ./nix/modules/nixos.nix self;
    };
}
