self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.home-player-shell;
  inherit (lib)
    mkEnableOption
    mkIf
    mkOption
    types
    ;
  flakePkgs = self.packages.${pkgs.stdenv.hostPlatform.system};

  moonlight = flakePkgs.moonlight.override {
    inherit (cfg.moonlight) package settings;
  };
  # The shell finds Moonlight on its own wrapper's PATH, so the configured one
  # has to be built into it. A package without .override (not from callPackage)
  # is run as given, with whatever Moonlight it was built with.
  shell =
    if cfg.package ? override then
      cfg.package.override { home-player-moonlight = moonlight; }
    else
      cfg.package;
in
{
  options.services.home-player-shell = {
    enable = mkEnableOption "the Home Player TV kiosk shell as a user service";

    package = mkOption {
      type = types.package;
      default = flakePkgs.shell;
      defaultText = lib.literalMD "the `shell` package from the home-player flake";
      description = "Kiosk shell package to run.";
    };

    extraEnvironment = mkOption {
      type = types.attrsOf types.str;
      default = { };
      example = {
        WAYLAND_DISPLAY = "wayland-1";
      };
      description = ''
        Extra environment for the shell unit. `GDK_BACKEND` and
        `HOMEPLAYER_MOTION` (`full`) are already set by the package wrapper
        and do not need repeating here. WebKit compositing is on; if the box
        is unstable, set `WEBKIT_DISABLE_COMPOSITING_MODE = "1"` and
        `HOMEPLAYER_MOTION = "fades"` here.
      '';
    };

    moonlight = {
      package = mkOption {
        type = types.package;
        default = pkgs.moonlight-qt;
        defaultText = lib.literalExpression "pkgs.moonlight-qt";
        description = ''
          Moonlight build the kiosk streams games with. It must keep upstream's
          `stream` and `pair --pin` command line. The default comes from this
          configuration's nixpkgs rather than the flake's, so its libva and
          Mesa match the host's graphics drivers and hardware decoding works.
        '';
      };

      settings = mkOption {
        type = types.attrsOf (
          types.nullOr (
            types.oneOf [
              types.bool
              types.int
              types.str
            ]
          )
        );
        default = { };
        example = {
          resolution = "3840x2160";
          fps = 60;
          bitrate = 80000;
          video-codec = "HEVC";
          hdr = true;
          audio-config = "5.1-surround";
        };
        description = ''
          Preferences passed to every `moonlight stream`, named as Moonlight's
          own options without the leading `--` (see `moonlight stream --help`):
          `true` gives `--name`, `false` gives `--no-name`, a string or number
          gives `--name value`, and `null` drops one of the defaults so
          Moonlight's saved preference applies.

          Merged over the kiosk defaults: `display-mode = "fullscreen"`,
          `mute-on-focus-loss = false`, `keep-awake = true`,
          `frame-pacing = true`, `capture-system-keys = "fullscreen"`.

          These apply to that stream only and are never written to
          `Moonlight.conf`, which also holds the pairing state and so stays
          writable by Moonlight.
        '';
      };
    };

    configureKde = mkEnableOption ''
      handing the remote's Power, volume and media keys to Home Player rather
      than KDE Plasma, using the homescreen's ring as the cursor, keeping the kiosk's overlay window above games, and holding
      a launching app or stream out of sight until it is ready (a KWin
      script), by running `scripts/kde-remote-setup.sh` on activation. Power and volume
      key changes apply from the next login. The kiosk user also needs read
      access to `/dev/input` (the `input` group) for these keys to be read
    '';

    backend = {
      enable = mkEnableOption ''
        a user-level backend unit. Use this on hosts that are not NixOS, where
        {option}`services.home-player` is unavailable; on NixOS prefer the
        system service
      '';

      package = mkOption {
        type = types.package;
        default = flakePkgs.backend;
        defaultText = lib.literalMD "the `backend` package from the home-player flake";
        description = "Backend package for the user-level unit.";
      };

      configFile = mkOption {
        type = types.nullOr types.path;
        default = null;
        description = ''
          Config path passed as `--config`. When null the backend uses its own
          default, `~/.config/home-player/config.yaml`.
        '';
      };
    };
  };

  config = mkIf cfg.enable (
    lib.mkMerge [
      {
        # The same wrapped Moonlight on the session PATH, for pairing or
        # streaming by hand with the kiosk's preferences.
        home.packages = [ moonlight ];

        systemd.user.services.home-player-shell = {
          Unit = {
            Description = "Home Player TV Kiosk";
            After = [
              "home-player-backend.service"
              "graphical-session.target"
            ];
            PartOf = [ "graphical-session.target" ];
          };
          Service = {
            ExecStart = lib.getExe shell;
            Restart = "on-failure";
            RestartSec = 5;
            Environment = lib.mapAttrsToList (n: v: "${n}=${v}") cfg.extraEnvironment;
          };
          Install.WantedBy = [ "graphical-session.target" ];
        };
      }

      (mkIf cfg.configureKde {
        # The KWin script that keeps a launching app or stream out of sight
        # until the kiosk reveals it. kde-remote-setup.sh enables it.
        xdg.dataFile."kwin/scripts/homeplayerhold".source = ../../scripts/kwin/homeplayerhold;
        # The homescreen's ring as the desktop's cursor; kde-remote-setup.sh
        # picks it when it is here.
        xdg.dataFile."icons/HomePlayer".source = "${flakePkgs.cursor}/share/icons/HomePlayer";

        home.activation.homePlayerKde = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
          PATH=${
            lib.makeBinPath [
              pkgs.kdePackages.kconfig
              pkgs.kdePackages.qttools
              pkgs.coreutils
              pkgs.gnugrep
            ]
          }:$PATH ${pkgs.bash}/bin/bash ${../../scripts/kde-remote-setup.sh}
        '';
      })

      (mkIf cfg.backend.enable {
        # Matches the hand-written systemd/home-player-shell.service: the shell
        # is useless without the backend, so pull it in rather than only
        # ordering after it. Only meaningful when the user-level backend unit
        # is the one being managed here.
        systemd.user.services.home-player-shell.Unit.Wants = [ "home-player-backend.service" ];

        systemd.user.services.home-player-backend = {
          Unit = {
            Description = "Home Player Backend";
            After = [ "network.target" ];
          };
          Service = {
            ExecStart =
              "${lib.getExe cfg.backend.package}"
              + lib.optionalString (cfg.backend.configFile != null) " --config ${cfg.backend.configFile}";
            Restart = "on-failure";
            RestartSec = 5;
            Environment = [ "PYTHONUNBUFFERED=1" ];
          };
          Install.WantedBy = [ "default.target" ];
        };
      })
    ]
  );
}
