{
  description = "Home Player — TV homescreen backend, web UI, and kiosk shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Splits each Rust build into a dependencies derivation (keyed on Cargo.lock
  # and Cargo.toml only) and the crate itself, so a source edit in web/ or
  # shell/ recompiles one crate rather than every dependency. crane has no
  # inputs of its own, so it adds nothing for consumers to `follows`.
  inputs.crane.url = "github:ipetkov/crane";

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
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
        home-player-web = final.callPackage ./nix/web.nix { craneLib = crane.mkLib final; };
        home-player-moonlight = final.callPackage ./nix/moonlight.nix { };
        home-player-shell = final.callPackage ./nix/shell.nix { craneLib = crane.mkLib final; };
        home-player-cursor = final.callPackage ./nix/cursor.nix { };
      };

      packages = forAllSystems (pkgs: {
        backend = pkgs.home-player-backend;
        web = pkgs.home-player-web;
        shell = pkgs.home-player-shell;
        moonlight = pkgs.home-player-moonlight;
        cursor = pkgs.home-player-cursor;
        default = pkgs.home-player-backend;
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.callPackage ./nix/devshell.nix { };
      });

      checks = forAllSystems (
        pkgs:
        import ./nix/checks.nix {
          inherit self nixpkgs pkgs;
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);

      nixosModules.default = import ./nix/modules/nixos.nix self;
      homeModules.default = import ./nix/modules/home-manager.nix self;
    };
}
