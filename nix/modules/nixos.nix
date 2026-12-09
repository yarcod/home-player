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
  # KBLab's Swedish small model, q5_0; whisper-server reads it from the store.
  whisperModel = pkgs.fetchurl {
    url = "https://huggingface.co/KBLab/kb-whisper-small/resolve/main/ggml-model-q5_0.bin";
    hash = "sha256-Z2iDalGryQLkIMYTFT5tQYyQ6id06RMnTQKrIxcCJbc=";
  };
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
          backend.host = "127.0.0.1";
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
      description = ''
        Open the backend port. Leave off when only the local shell connects.

        The backend has **no authentication on any route**: `/proxy/…`
        forwards arbitrary upstream paths with the Jellyfin/Sonarr/Radarr API
        key attached, and `/games/…/launch` drives GPU and VM orchestration.
        Only open this on a network you trust completely.
      '';
    };

    web = {
      enable = mkEnableOption "serving the web UI over HTTP via nginx" // {
        description = ''
          Whether to serve the built web UI over HTTP via nginx.

          Limitation, as of this branch: the bundle in {option}`web.package`
          has `http://127.0.0.1:9600` compiled into it (`web/index.html` sets
          `window.__HOMEPLAYER_BACKEND__`), and the backend only allows
          loopback and `tauri://` CORS origins. A browser on another device
          would therefore call *its own* loopback and be refused. Until the
          frontend gains a configurable backend origin, this is useful only
          from the box itself — for example to check the UI over an SSH
          tunnel without starting the kiosk shell.

          This option also does not open port 80;
          {option}`services.home-player.openFirewall` covers the backend port
          only.
        '';
      };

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

    cec.device = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "/dev/cec0";
      description = ''
        Kernel CEC adapter that reaches the TV (`cec-ctl --list-devices` names
        them). When set, the backend turns the TV on and off over HDMI-CEC
        before trying Home Assistant: it may open the device (the `video`
        group) and finds `cec-ctl` on its PATH. Null leaves TV power to Home
        Assistant alone.
      '';
    };

    voice = {
      enable = mkEnableOption "voice search from the remote's microphone";
      whisper = {
        port = mkOption {
          type = types.port;
          default = 8091;
          description = "Loopback port of the resident whisper.cpp server that transcribes the recording.";
        };
        threads = mkOption {
          type = types.ints.positive;
          default = 6;
          description = "CPU threads whisper.cpp may use.";
        };
      };
    };

    remote.wakeUsbIds = mkOption {
      type = types.listOf (types.strMatching "[0-9a-f]{4}:[0-9a-f]{4}");
      default = [ ];
      example = [ "1d57:ad02" ];
      description = ''
        `vendor:product` ids (as `lsusb` prints them) of USB receivers allowed
        to wake the box from suspend — the remote's dongle, so its Power key
        wakes the box. The board's firmware must also allow wake from USB.
      '';
    };
  };

  config = mkIf cfg.enable (
    lib.mkMerge [
      {
        # StateDirectory= is always interpreted relative to /var/lib, so a
        # stateDir anywhere else would have systemd silently create and hand
        # over /var/lib/<basename> while the unit's WorkingDirectory pointed
        # somewhere that never gets created.
        assertions = [
          {
            assertion = lib.hasPrefix "/var/lib/" cfg.stateDir;
            message = "services.home-player.stateDir must live under /var/lib (systemd StateDirectory=).";
          }
        ];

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

          environment = {
            PYTHONUNBUFFERED = "1";
            # The desktop provider and the icon lookup find the system's apps
            # and icons through this; a unit's environment does not carry it.
            XDG_DATA_DIRS = "/run/current-system/sw/share";
          };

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

      (mkIf (cfg.cec.device != null) {
        services.home-player.settings.cec.device = lib.mkDefault cfg.cec.device;
        systemd.services.home-player-backend = {
          path = [ pkgs.v4l-utils ];
          # /dev/cecN is root:video 0660.
          serviceConfig.SupplementaryGroups = [ "video" ];
        };
      })

      (mkIf cfg.voice.enable {
        services.home-player.settings.voice.whisper_url =
          lib.mkDefault "http://127.0.0.1:${toString cfg.voice.whisper.port}";
        systemd.services.home-player-whisper = {
          description = "Home Player speech-to-text (whisper.cpp, Swedish)";
          wantedBy = [ "multi-user.target" ];
          before = [ "home-player-backend.service" ];
          serviceConfig = {
            ExecStart = lib.escapeShellArgs [
              "${pkgs.whisper-cpp}/bin/whisper-server"
              "-m"
              "${whisperModel}"
              "-l"
              "sv"
              "-t"
              (toString cfg.voice.whisper.threads)
              "-ac"
              "512"
              "--host"
              "127.0.0.1"
              "--port"
              (toString cfg.voice.whisper.port)
            ];
            Restart = "on-failure";
            RestartSec = 5;
            Nice = 5;
            DynamicUser = true;
            NoNewPrivileges = true;
            ProtectSystem = "strict";
            ProtectHome = true;
            PrivateTmp = true;
            PrivateDevices = true;
            ProtectKernelTunables = true;
            ProtectControlGroups = true;
            RestrictAddressFamilies = [
              "AF_INET"
              "AF_INET6"
              "AF_UNIX"
            ];
            IPAddressDeny = "any";
            IPAddressAllow = "localhost";
          };
        };
        systemd.services.home-player-backend = {
          path = [ pkgs.alsa-utils ];
          # /dev/snd/* is root:audio 0660.
          serviceConfig.SupplementaryGroups = [ "audio" ];
        };
      })

      (mkIf (cfg.remote.wakeUsbIds != [ ]) {
        services.udev.extraRules = lib.concatMapStrings (
          id:
          let
            parts = lib.splitString ":" id;
          in
          ''
            ACTION=="add", SUBSYSTEM=="usb", ATTR{idVendor}=="${builtins.elemAt parts 0}", ATTR{idProduct}=="${builtins.elemAt parts 1}", ATTR{power/wakeup}="enabled"
          ''
        ) cfg.remote.wakeUsbIds;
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
