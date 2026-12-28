{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.bootvine;
  inherit (cfg) kmsconSettings;
  inherit (kmsconSettings)
    terminalIn
    initrdSystemctl
    moduleLoadingUnit
    shellAndShutdownUnits
    ;
  kmsconAfterModuleLoading = terminalIn "initrdStartup" == "kmscon";
  virtualTerminalWhileLoading = terminalIn "initrdModuleLoading" == "virtual-terminal";
in
{
  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      (lib.mkIf kmsconAfterModuleLoading {
        boot.initrd.kernelModules = [ "evdev" ];

        boot.initrd.systemd = {
          storePaths = [
            kmsconSettings.systemKmscon.package
            kmsconSettings.kmsconConfigSource
            kmsconSettings.kmsconFontsConf
            kmsconSettings.kmsconFontFiles
            (lib.getLib pkgs.fontconfig)
            pkgs.xkeyboard_config
            initrdSystemctl
          ];
          services.bootvine = kmsconSettings.kmsconBootService {
            systemctl = initrdSystemctl;
            unitsToWaitFor = lib.optional virtualTerminalWhileLoading moduleLoadingUnit;
          };
        };
      })
      (lib.mkIf (kmsconAfterModuleLoading && virtualTerminalWhileLoading) {
        boot.initrd.systemd.services = {
          bootvine.serviceConfig = {
            TTYReset = false;
            ExecStartPre = lib.mkForce [
              ""
              "-${initrdSystemctl} stop bootvine-virtual-terminal.service"
              "${lib.getExe cfg.package} save-console-state"
              "-${initrdSystemctl} --no-block stop systemd-ask-password-console.path systemd-ask-password-console.service"
            ];
          };
          bootvine-virtual-terminal = {
            description = "Live dependency tree of boot jobs until kmscon starts";
            wantedBy = [ "sysinit.target" ];
            before = shellAndShutdownUnits;
            conflicts = shellAndShutdownUnits;
            unitConfig.DefaultDependencies = false;
            environment.BOOTVINE_LOG_LEVEL = cfg.logLevel;
            serviceConfig = {
              ExecCondition = "${lib.getExe cfg.package} boot-in-progress";
              ExecStartPre = "${lib.getExe cfg.package} save-console-state";
              ExecStart = lib.getExe cfg.package;
              ExecStopPost = "${lib.getExe cfg.package} restore-console-state --status-output unless-clean-exit";
              StandardInput = "tty";
              StandardOutput = "tty";
              StandardError = "journal";
              TTYPath = "/dev/tty12";
              TTYReset = false;
              TTYVTDisallocate = false;
            };
          };
        };
      })
    ]
  );
}
