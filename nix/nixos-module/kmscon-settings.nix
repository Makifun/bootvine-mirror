{
  config,
  lib,
  pkgs,
  utils,
}:
let
  cfg = config.services.bootvine;
  settingsFormat = pkgs.formats.toml { };
  canRunPackage = pkgs.stdenv.buildPlatform.canExecute pkgs.stdenv.hostPlatform;
  kmsconCfg = cfg.kmscon;
  initrdKmsconCfg = cfg.initrd.kmscon;
  systemKmscon = config.services.kmscon;
  kmsconFontName = systemKmscon.config.font-name or "monospace";
  kmsconXkbSettings = lib.optionalAttrs systemKmscon.useXkbConfig (
    lib.filterAttrs (_: value: value != "") {
      xkb-layout = config.services.xserver.xkb.layout;
      xkb-model = config.services.xserver.xkb.model;
      xkb-options = config.services.xserver.xkb.options;
      xkb-variant = config.services.xserver.xkb.variant;
    }
  );
  kmsconConfigFormat = pkgs.formats.keyValue {
    mkKeyValue =
      setting: value:
      if lib.isBool value then
        lib.optionalString (!value) "no-" + setting
      else
        "${setting}=${toString value}";
  };
  kmsconFlatSettings =
    kmsconXkbSettings
    // lib.filterAttrs (_: value: value != null) systemKmscon.config
    // {
      hwaccel = false;
      libseat = false;
    };
  kmsconConfigDirectory = pkgs.linkFarm "bootvine-kmscon-config" {
    "kmscon.conf" = kmsconConfigFormat.generate "kmscon.conf" kmsconFlatSettings;
  };
  kmsconTomlPaths = {
    font-name = [
      "font"
      "name"
    ];
    font-size = [
      "font"
      "size"
    ];
    font-engine = [
      "font"
      "engine"
    ];
    palette = [
      "palette"
      "name"
    ];
    xkb-layout = [
      "keyboard"
      "layout"
    ];
    xkb-model = [
      "keyboard"
      "model"
    ];
    xkb-variant = [
      "keyboard"
      "variant"
    ];
    xkb-options = [
      "keyboard"
      "options"
    ];
    hwaccel = [
      "video"
      "hwaccel"
    ];
    drm = [
      "video"
      "drm"
    ];
    libseat = [ "libseat" ];
  }
  // lib.listToAttrs (
    map (
      colorName:
      lib.nameValuePair "palette-${colorName}" [
        "palette"
        colorName
      ]
    ) kmsconPaletteColorNames
  );
  kmsconPaletteColorNames = [
    "black"
    "red"
    "green"
    "yellow"
    "blue"
    "magenta"
    "cyan"
    "light-grey"
    "dark-grey"
    "light-red"
    "light-green"
    "light-yellow"
    "light-blue"
    "light-magenta"
    "light-cyan"
    "white"
    "foreground"
    "background"
  ];
  kmsconHexColor =
    commaSeparatedRgb:
    "#"
    + lib.concatMapStrings (
      channel: lib.fixedWidthString 2 "0" (lib.toLower (lib.toHexString (lib.toInt (lib.trim channel))))
    ) (lib.splitString "," commaSeparatedRgb);
  kmsconTomlValue =
    setting: value: if lib.hasPrefix "palette-" setting then kmsconHexColor value else value;
  kmsconUnmappedSettings = lib.attrNames (
    lib.removeAttrs kmsconFlatSettings (lib.attrNames kmsconTomlPaths)
  );
  kmsconTomlSettings =
    lib.foldl' lib.recursiveUpdate
      {
        terminal.reset-env = false;
        mouse.enabled = false;
        video.keep-mode = true;
      }
      (
        lib.mapAttrsToList (
          setting: value: lib.setAttrByPath kmsconTomlPaths.${setting} (kmsconTomlValue setting value)
        ) (lib.intersectAttrs kmsconTomlPaths kmsconFlatSettings)
      );
  kmsconTomlFile = settingsFormat.generate "bootvine-kmscon.toml" kmsconTomlSettings;
  kmsconLaunchArguments = {
    conf = [
      "--configdir=${kmsconConfigDirectory}"
      "--vt=12"
      "--switchvt"
      "--oneshot"
      "--no-issue"
      "--no-reset-env"
      "--no-mouse"
    ];
    toml = [
      "--config=${kmsconTomlFile}"
      "--vt=12"
      "--switchvt"
      "--oneshot"
      "--no-issue"
    ]
    ++ lib.optional (lib.elem cfg.logLevel [
      "debug"
      "trace"
    ]) "--verbose";
  };
  kmsconConfigSource =
    {
      conf = kmsconConfigDirectory;
      toml = kmsconTomlFile;
    }
    .${kmsconCfg.configFormat};
  fontFileCopyingPackage =
    if canRunPackage then cfg.package else pkgs.buildPackages.callPackage ../package.nix { };
  kmsconFontFiles =
    pkgs.runCommand "bootvine-kmscon-fonts"
      {
        BOOTVINE_FONTCONFIG_LIBRARY = "${lib.getLib pkgs.buildPackages.fontconfig}/lib/libfontconfig.so.1";
        FONTCONFIG_FILE = pkgs.makeFontsConf {
          fontDirectories = config.fonts.packages;
          impureFontDirectories = [ ];
          includes = [ "${config.environment.etc.fonts.source}/conf.d" ];
        };
      }
      ''
        export XDG_CACHE_HOME=$TMPDIR
        ${lib.getExe fontFileCopyingPackage} copy-font-files ${lib.escapeShellArg kmsconFontName} $out
      '';
  kmsconFontsConf = pkgs.makeFontsConf {
    fontDirectories = [ kmsconFontFiles ];
    impureFontDirectories = [ ];
    includes = [ ];
  };
  kmsconService = bootvineArguments: {
    unitConfig.SurviveFinalKillSignal = true;
    environment = {
      BOOTVINE_TERMINAL_FONT = kmsconFontName;
      DBUS_SYSTEM_BUS_ADDRESS = "null";
      FONTCONFIG_FILE = "${kmsconFontsConf}";
      BOOTVINE_FONTCONFIG_LIBRARY = "${lib.getLib pkgs.fontconfig}/lib/libfontconfig.so.1";
      XKB_CONFIG_ROOT = "${pkgs.xkeyboard_config}/share/X11/xkb";
    };
    serviceConfig = {
      ExecStart = [
        ""
        (utils.escapeSystemdExecArgs (
          [
            (lib.getExe systemKmscon.package)
          ]
          ++ kmsconLaunchArguments.${kmsconCfg.configFormat}
          ++ [
            "--login"
            "--"
            (lib.getExe cfg.package)
          ]
          ++ bootvineArguments
        ))
      ];
      StandardInput = "null";
      StandardOutput = "journal";
    };
  };
  kmsconBootService =
    {
      systemctl,
      unitsToWaitFor,
    }:
    lib.recursiveUpdate (kmsconService [ ]) {
      after = unitsToWaitFor ++ [
        "systemd-udevd.service"
        "systemd-udev-trigger.service"
        "systemd-ask-password-console.path"
      ];
      serviceConfig = {
        ExecStartPre = "-${systemctl} --no-block stop systemd-ask-password-console.path systemd-ask-password-console.service";
        ExecStopPost = "-${systemctl} --no-block start systemd-ask-password-console.path";
      };
    };
  shellAndShutdownUnits = [
    "shutdown.target"
    "emergency.service"
    "rescue.service"
  ];
  stageTwoSystemctl = lib.getExe' config.systemd.package "systemctl";
  initrdSystemctl = lib.getExe' config.boot.initrd.systemd.package "systemctl";
  terminalIn = phase: cfg.phases.${phase}.terminal;
in
{
  inherit
    systemKmscon
    kmsconService
    kmsconBootService
    kmsconConfigSource
    kmsconFontsConf
    kmsconFontFiles
    kmsconUnmappedSettings
    shellAndShutdownUnits
    stageTwoSystemctl
    initrdSystemctl
    terminalIn
    ;
  moduleLoadingUnit = "systemd-modules-load.service";
  bootPhases = [
    "initrdModuleLoading"
    "initrdStartup"
    "stageTwoModuleLoading"
    "stageTwoStartup"
  ];
}
