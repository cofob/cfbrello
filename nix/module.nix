self:
{ config, lib, pkgs, ... }:

let
  inherit (lib) mkEnableOption mkIf mkOption optional optionalAttrs types;
  cfg = config.services.cfbrello;
  address = "127.0.0.1:${toString cfg.port}";
in
{
  options.services.cfbrello = {
    enable = mkEnableOption "cfbrello, a kanban board for you and your teams";

    package = mkOption {
      type = types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = "the package of this flake";
      description = "Package to use.";
    };

    domain = mkOption {
      type = types.str;
      example = "board.example.com";
      description = "Domain of the site. It must have HTTPS.";
    };

    port = mkOption {
      type = types.port;
      default = 8080;
      description = "Local port for the HTTPS proxy.";
    };

    ownerSub = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "ID of the first administrator, who invites the others. Without it, sign in one time to see your ID.";
    };

    clientSecretFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = "/run/agenix/cfbrello";
      description = "File with the secret of the OIDC client. Only root must be able to read it.";
    };

    googleClientId = mkOption {
      type = types.nullOr types.str;
      default = null;
      description = "OAuth client for Google Calendar and Google Tasks.";
    };

    googleClientSecretFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      description = "File with the secret of the OAuth client for Google. Only root must be able to read it.";
    };

    mail = {
      from = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "cfbrello <board@example.com>";
        description = "Sender of the mails. Without it, people see notifications only on the site, and invitations are links.";
      };

      url = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "smtps://mail.example.com";
        description = "Mail server: `smtps://host` for TLS, or `smtp://host:587?tls=required` for STARTTLS.";
      };

      user = mkOption {
        type = types.nullOr types.str;
        default = null;
        description = "User of the mail server.";
      };

      passwordFile = mkOption {
        type = types.nullOr types.path;
        default = null;
        description = "File with the password of the mail server. Only root must be able to read it.";
      };
    };

    push = {
      appFile = mkOption {
        type = types.nullOr types.path;
        default = null;
        description = "File google-services.json of a Firebase project, which wakes the Android app.";
      };

      serviceAccountFile = mkOption {
        type = types.nullOr types.path;
        default = null;
        description = "File with the key of a service account of the same project. Only root must be able to read it.";
      };
    };

    s3SecretKeyFile = mkOption {
      type = types.nullOr types.path;
      default = null;
      description = "File with the secret access key for S3. Only root must be able to read it.";
    };

    maxUploadMb = mkOption {
      type = types.ints.positive;
      default = 100;
      description = "Largest attachment in MB.";
    };

    environment = mkOption {
      type = types.attrsOf types.str;
      default = { };
      example = { CFBRELLO_OIDC_ISSUER = "https://auth.example.com/realms/main"; };
      description = "Other variables. `cfbrello --help` shows them. Do not put secrets here.";
    };

    nginx = mkEnableOption "a virtual host in nginx with a certificate from ACME";
  };

  config = mkIf cfg.enable {
    assertions = [
      {
        assertion = (cfg.mail.url == null) == (cfg.mail.from == null);
        message = "services.cfbrello.mail needs both url and from.";
      }
      {
        assertion = (cfg.push.appFile == null) == (cfg.push.serviceAccountFile == null);
        message = "services.cfbrello.push needs both appFile and serviceAccountFile.";
      }
    ];

    systemd.services.cfbrello = {
      description = "cfbrello kanban board";
      wantedBy = [ "multi-user.target" ];
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      environment = {
        CFBRELLO_PUBLIC_URL = "https://${cfg.domain}";
        CFBRELLO_LISTEN = address;
        CFBRELLO_DATA_DIR = "%S/cfbrello";
        CFBRELLO_MAX_UPLOAD_MB = toString cfg.maxUploadMb;
      }
      // optionalAttrs (cfg.ownerSub != null) { CFBRELLO_OWNER_SUB = cfg.ownerSub; }
      // optionalAttrs (cfg.clientSecretFile != null) { CFBRELLO_OIDC_CLIENT_SECRET_FILE = "%d/client-secret"; }
      // optionalAttrs (cfg.googleClientId != null) { CFBRELLO_GOOGLE_CLIENT_ID = cfg.googleClientId; }
      // optionalAttrs (cfg.googleClientSecretFile != null) { CFBRELLO_GOOGLE_CLIENT_SECRET_FILE = "%d/google-secret"; }
      // optionalAttrs (cfg.mail.url != null) { CFBRELLO_SMTP_URL = cfg.mail.url; }
      // optionalAttrs (cfg.mail.from != null) { CFBRELLO_MAIL_FROM = cfg.mail.from; }
      // optionalAttrs (cfg.mail.user != null) { CFBRELLO_SMTP_USER = cfg.mail.user; }
      // optionalAttrs (cfg.mail.passwordFile != null) { CFBRELLO_SMTP_PASSWORD_FILE = "%d/smtp-password"; }
      // optionalAttrs (cfg.push.appFile != null) { CFBRELLO_FCM_APP_FILE = "%d/fcm-app"; }
      // optionalAttrs (cfg.push.serviceAccountFile != null) { CFBRELLO_FCM_SERVICE_ACCOUNT_FILE = "%d/fcm-account"; }
      // optionalAttrs (cfg.s3SecretKeyFile != null) { CFBRELLO_S3_SECRET_ACCESS_KEY_FILE = "%d/s3-secret"; }
      // cfg.environment;

      serviceConfig = {
        ExecStart = lib.getExe cfg.package;
        Restart = "on-failure";
        DynamicUser = true;
        StateDirectory = "cfbrello";
        StateDirectoryMode = "0700";
        LoadCredential =
          optional (cfg.clientSecretFile != null) "client-secret:${cfg.clientSecretFile}"
          ++ optional (cfg.googleClientSecretFile != null) "google-secret:${cfg.googleClientSecretFile}"
          ++ optional (cfg.mail.passwordFile != null) "smtp-password:${cfg.mail.passwordFile}"
          ++ optional (cfg.push.appFile != null) "fcm-app:${cfg.push.appFile}"
          ++ optional (cfg.push.serviceAccountFile != null) "fcm-account:${cfg.push.serviceAccountFile}"
          ++ optional (cfg.s3SecretKeyFile != null) "s3-secret:${cfg.s3SecretKeyFile}";

        CapabilityBoundingSet = "";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        PrivateDevices = true;
        PrivateUsers = true;
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHome = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible";
        RestrictAddressFamilies = [ "AF_INET" "AF_INET6" "AF_UNIX" ];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [ "@system-service" "~@privileged" ];
        UMask = "0077";
      };
    };

    services.nginx = mkIf cfg.nginx {
      enable = true;
      virtualHosts.${cfg.domain} = {
        enableACME = true;
        forceSSL = true;
        locations."/" = {
          proxyPass = "http://${address}";
          # Live updates stay open, and large files go through without a copy on the disk.
          extraConfig = ''
            proxy_set_header Host $host;
            proxy_http_version 1.1;
            proxy_buffering off;
            proxy_request_buffering off;
            proxy_read_timeout 1h;
            client_max_body_size ${toString (cfg.maxUploadMb + 1)}m;
          '';
        };
      };
    };
  };
}
