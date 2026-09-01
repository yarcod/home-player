self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.home-player;
  inherit (lib)
    mkEnableOption
    mkIf
    mkOption
    types
    ;
  yamlFormat = pkgs.formats.yaml { };
  configFile = yamlFormat.generate "home-player-config.yaml" cfg.settings;
in
{
  options.services.home-player = {
    enable = mkEnableOption "the Home Player backend";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.backend;
      defaultText = lib.literalMD "the `backend` package from the home-player flake";
      description = "Backend package to run.";
    };

    user = mkOption {
      type = types.str;
      default = "home-player";
      description = "User account the backend runs as.";
    };

    group = mkOption {
      type = types.str;
      default = "home-player";
      description = "Group the backend runs as.";
    };

    stateDir = mkOption {
      type = types.path;
      default = "/var/lib/home-player";
      description = ''
        Writable state directory (arrivals, GPU profiles, caches).

        Must stay under `/var/lib`: it is passed to systemd's
        `StateDirectory=`, which is always relative to `/var/lib` and
        rejects absolute paths outside it.
      '';
    };

    settings = mkOption {
      type = yamlFormat.type;
      default = { };
      description = ''
        Contents of `config.yaml`, rendered to the Nix store.

        Because the store is world-readable, do not put secrets here. Use
        `''${env:NAME}` references and supply the values through
        {option}`services.home-player.environmentFile`. `op://` references
        cannot resolve inside this hardened unit, which has no 1Password
        session — keep those for interactive development.
      '';
      example = lib.literalExpression ''
        {
          backend.host = "0.0.0.0";
          backend.port = 9600;
          providers.jellyfin = {
            url = "https://media.example.com";
            api_key = "''${env:JELLYFIN_API_KEY}";
          };
        }
      '';
    };

    environmentFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = "/run/secrets/home-player.env";
      description = ''
        `KEY=value` file read by systemd, outside the Nix store. Each key
        becomes available to `''${env:KEY}` references in {option}`settings`.
      '';
    };

    openFirewall = mkOption {
      type = types.bool;
      default = false;
      description = "Open the backend port. Leave off when only the local shell connects.";
    };

    web = {
      enable = mkEnableOption "serving the web UI over HTTP via nginx";

      package = mkOption {
        type = types.package;
        default = self.packages.${pkgs.stdenv.hostPlatform.system}.web;
        defaultText = lib.literalMD "the `web` package from the home-player flake";
        description = "Built web UI to serve. The package output is the document root.";
      };

      virtualHost = mkOption {
        type = types.str;
        default = "home-player";
        description = "nginx virtual host name for the web UI.";
      };
    };

    wakeOnLan = {
      enable = mkEnableOption "re-arming Wake-on-LAN on wired interfaces at boot";
    };
  };

  config = mkIf cfg.enable (
    lib.mkMerge [
      {
        users.users.${cfg.user} = {
          isSystemUser = true;
          inherit (cfg) group;
          home = cfg.stateDir;
        };
        users.groups.${cfg.group} = { };

        systemd.services.home-player-backend = {
          description = "Home Player Backend";
          wantedBy = [ "multi-user.target" ];
          after = [ "network.target" ];

          environment.PYTHONUNBUFFERED = "1";

          serviceConfig = {
            ExecStart = "${lib.getExe cfg.package} --config ${configFile}";
            User = cfg.user;
            Group = cfg.group;
            Restart = "on-failure";
            RestartSec = 5;

            StateDirectory = baseNameOf cfg.stateDir;
            WorkingDirectory = cfg.stateDir;
            EnvironmentFile = lib.optional (cfg.environmentFile != null) cfg.environmentFile;

            # Not DynamicUser: it would conflict with the user/group options and
            # with a stateDir the operator can inspect.
            NoNewPrivileges = true;
            PrivateTmp = true;
            ProtectHome = true;
            ProtectSystem = "strict";
            ProtectKernelTunables = true;
            ProtectControlGroups = true;
            RestrictSUIDSGID = true;
          };
        };

        networking.firewall.allowedTCPPorts = lib.optional cfg.openFirewall (
          cfg.settings.backend.port or 9600
        );
      }

      (mkIf cfg.web.enable {
        services.nginx = {
          enable = true;
          virtualHosts.${cfg.web.virtualHost} = {
            root = "${cfg.web.package}";
            locations."/".tryFiles = "$uri $uri/ /index.html";
          };
        };
      })

      (mkIf cfg.wakeOnLan.enable {
        systemd.services.home-player-wol = {
          description = "Arm Wake-on-LAN on wired interfaces for the Home Player TV box";
          wantedBy = [ "multi-user.target" ];
          after = [ "network-online.target" ];
          wants = [ "network-online.target" ];
          path = [ pkgs.ethtool ];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            ExecStart = "${pkgs.bash}/bin/bash ${../../scripts/arm-wol.sh}";
          };
        };
      })
    ]
  );
}
