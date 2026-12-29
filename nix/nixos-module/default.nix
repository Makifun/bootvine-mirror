{
  config,
  lib,
  pkgs,
  utils,
  ...
}:
let
  cfg = config.services.bootvine;
  settingsFormat = pkgs.formats.toml { };
  effectiveSettings = cfg.settings;
  uncheckedConfigFile = settingsFormat.generate "bootvine-unchecked.toml" effectiveSettings;
  canRunPackage = pkgs.stdenv.buildPlatform.canExecute pkgs.stdenv.hostPlatform;
  configFile = pkgs.runCommand "bootvine.toml" { } ''
    ${lib.optionalString canRunPackage "${lib.getExe cfg.package} check ${uncheckedConfigFile}"}
    cp ${uncheckedConfigFile} $out
  '';
  hasSettings = effectiveSettings != { };
  kmsconSettings = import ./kmscon-settings.nix {
    inherit
      config
      lib
      pkgs
      utils
      ;
  };
  inherit (kmsconSettings) terminalIn bootPhases;
  initrdLoadsNvidiaDisplayDriver = lib.elem "nvidia_drm" config.boot.initrd.kernelModules;
  terminalByKmsconDefault = if cfg.kmscon.enable then "kmscon" else "virtual-terminal";
  terminalByKmsconDefaultText = ''if config.services.bootvine.kmscon.enable then "kmscon" else "virtual-terminal"'';
  terminalOption =
    {
      default,
      defaultText,
      phaseDescription,
    }:
    lib.mkOption {
      type = lib.types.enum [
        "virtual-terminal"
        "kmscon"
      ];
      inherit default;
      defaultText = lib.literalExpression defaultText;
      description = ''
        Where bootvine draws ${phaseDescription}: on the virtual terminal with
        the kernel's console font, or inside kmscon with a TrueType font.
        During one boot the terminal can change from the virtual terminal to
        kmscon, not back.
      '';
    };
  terminalRank = {
    virtual-terminal = 0;
    kmscon = 1;
  };
  bootPhaseRanks = map (phase: terminalRank.${terminalIn phase}) bootPhases;
  usesKmscon = lib.any (phase: terminalIn phase == "kmscon") (bootPhases ++ [ "systemShutdown" ]);
  perPartColorTables = lib.attrNames (lib.filterAttrs (_: lib.isAttrs) (cfg.settings.colors or { }));
in
{
  disabledModules = [ "services/system/bootvine.nix" ];

  imports = [
    ./phases/initrd.nix
    ./phases/stage-two.nix
    ./phases/system-shutdown.nix
    (lib.mkRemovedOptionModule [ "services" "bootvine" "theme" ] ''
      bootvine draws with the 16 terminal colours. Set their look with
      console.colors on the virtual terminal, or services.kmscon.config.palette
      under kmscon.
    '')
  ];

  options.services.bootvine = {
    enable = lib.mkEnableOption ''
      a live dependency tree of systemd jobs on the boot console. With a
      systemd initrd it starts there and survives the switch to the real root;
      otherwise it starts in stage 2. It hands the console back once the
      display manager switches to its terminal or the default target is
      reached, and comes back
      for shutdown until systemd hands over to systemd-shutdown
    '';

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ../package.nix { };
      defaultText = lib.literalExpression "pkgs.callPackage <bootvine/nix/package.nix> { }";
      description = "The bootvine package, which ships the systemd unit.";
    };

    logLevel = lib.mkOption {
      type = lib.types.enum [
        "error"
        "warn"
        "info"
        "debug"
        "trace"
      ];
      default = "info";
      example = "debug";
      description = ''
        The least severe level bootvine writes to the journal, in the initrd
        and the real root. `debug` adds the steps of probing the terminal
        font, each attempt to reach systemd and the handling of password
        prompts.
      '';
    };

    settings = lib.mkOption {
      inherit (settingsFormat) type;
      default = { };
      example = {
        colors.running = 11;
        timing.keep-final-frame-for = "500ms";
      };
      description = ''
        Written to {file}`/etc/bootvine.toml`, in the real root and the
        initrd. `bootvine defaults --format nix` prints every key with its
        default; the build fails if `bootvine check` rejects the result.
      '';
    };

    kmscon.enable = lib.mkOption {
      type = lib.types.bool;
      default = config.services.kmscon.enable;
      defaultText = lib.literalExpression "config.services.kmscon.enable";
      description = ''
        Whether bootvine draws inside kmscon by default, with an anti-aliased
        TrueType font instead of the kernel's bitmap console font. This is
        the default of every {option}`services.bootvine.phases.<phase>.terminal`.
        kmscon's package, font and keyboard layout come from
        {option}`services.kmscon`, and the font from {option}`fonts.packages`.
      '';
    };

    kmsconSettings = lib.mkOption {
      type = lib.types.raw;
      default = kmsconSettings;
      internal = true;
      readOnly = true;
      description = "The kmscon units and files that the modules of each phase build on.";
    };

    phases = {
      initrdModuleLoading.terminal = terminalOption {
        default =
          if cfg.kmscon.enable && !initrdLoadsNvidiaDisplayDriver then "kmscon" else "virtual-terminal";
        defaultText = ''
          if config.services.bootvine.kmscon.enable
            && !(lib.elem "nvidia_drm" config.boot.initrd.kernelModules)
          then "kmscon" else "virtual-terminal"'';
        phaseDescription = "in the initrd until `systemd-modules-load.service` has finished. Choose `virtual-terminal` when the initrd loads a graphics driver, so kmscon starts on that driver's display; this is the default when `boot.initrd.kernelModules` lists `nvidia_drm`";
      };
      initrdStartup.terminal = terminalOption {
        default = terminalByKmsconDefault;
        defaultText = terminalByKmsconDefaultText;
        phaseDescription = "in the initrd once the kernel modules are loaded, and through the switch to the real root";
      };
      stageTwoModuleLoading.terminal = terminalOption {
        default = cfg.phases.initrdStartup.terminal;
        defaultText = "config.services.bootvine.phases.initrdStartup.terminal";
        phaseDescription = "in stage 2 until `systemd-modules-load.service` has finished";
      };
      stageTwoStartup.terminal = terminalOption {
        default = terminalByKmsconDefault;
        defaultText = terminalByKmsconDefaultText;
        phaseDescription = "in stage 2 once the kernel modules are loaded, and through the hand-over of the console";
      };
      systemShutdown.terminal = terminalOption {
        default = terminalByKmsconDefault;
        defaultText = terminalByKmsconDefaultText;
        phaseDescription = "during shutdown";
      };
    };

    kmscon.configFormat = lib.mkOption {
      type = lib.types.enum [
        "conf"
        "toml"
      ];
      default =
        if lib.versionOlder "10.1.3" config.services.kmscon.package.version then "toml" else "conf";
      defaultText = lib.literalExpression ''
        if lib.versionOlder "10.1.3" config.services.kmscon.package.version then "toml" else "conf"
      '';
      description = ''
        How bootvine configures kmscon. `conf` writes a {file}`kmscon.conf`
        and passes `--configdir`, `--no-reset-env` and `--no-mouse`, for kmscon
        10.1.3 and older. `toml` writes a {file}`kmscon.toml` and passes
        `--config`, for kmscon with the rewritten configuration, which ignores
        the old options and would reset bootvine's environment. Builds of
        kmscon from git `main` still report version 10.1.2 and need
        `toml` set explicitly. The `services.kmscon.config` keys `font-name`,
        `font-size`, `font-engine`, `palette`, `hwaccel`, `drm` and `xkb-*`
        are translated to the TOML tables.
      '';
    };
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      {
        environment = {
          systemPackages = [ cfg.package ];
          etc."bootvine.toml" = lib.mkIf hasSettings { source = configFile; };
        };

        boot.kernelParams = [ "systemd.show_status=auto" ];

        systemd = {
          packages = [ cfg.package ];
          services.bootvine = {
            wantedBy = [ "sysinit.target" ];
            environment.BOOTVINE_LOG_LEVEL = cfg.logLevel;
          };
          services.bootvine-shutdown = {
            wantedBy = [ "shutdown.target" ];
            environment.BOOTVINE_LOG_LEVEL = cfg.logLevel;
          };
          services.bootvine-preview-shutdown.environment.BOOTVINE_LOG_LEVEL = cfg.logLevel;
        };

        boot.initrd.systemd = {
          packages = [ cfg.package ];
          storePaths = [ (lib.getExe cfg.package) ];
          services.bootvine = {
            wantedBy = [ "sysinit.target" ];
            environment.BOOTVINE_LOG_LEVEL = cfg.logLevel;
          };
          contents."/etc/bootvine.toml" = lib.mkIf hasSettings { source = configFile; };
        };
      }
      {
        assertions = [
          {
            assertion = bootPhaseRanks == lib.sort lib.lessThan bootPhaseRanks;
            message = "services.bootvine.phases: a boot can go from the virtual terminal to kmscon, not from kmscon back to the virtual terminal.";
          }
          {
            assertion = perPartColorTables == [ ];
            message = "services.bootvine.settings.colors.${lib.concatStringsSep ", " perPartColorTables}: colours are no longer set per part of the screen. Set each role once, such as services.bootvine.settings.colors.running; `bootvine defaults --format nix` lists the roles.";
          }
        ];
      }
      (lib.mkIf usesKmscon {
        assertions = [
          {
            assertion = config.fonts.fontconfig.enable;
            message = "bootvine inside kmscon needs fonts.fontconfig.enable to pick kmscon's font.";
          }
        ];

        warnings =
          lib.optional (cfg.kmscon.configFormat == "toml" && kmsconSettings.kmsconUnmappedSettings != [ ])
            "services.bootvine.kmscon.configFormat = \"toml\" has no kmscon.toml setting for services.kmscon.config keys ${lib.concatStringsSep ", " kmsconSettings.kmsconUnmappedSettings}; bootvine's kmscon ignores them.";
      })
    ]
  );
}
