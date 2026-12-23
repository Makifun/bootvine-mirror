{
  config,
  lib,
  ...
}:
let
  cfg = config.services.bootvine;
  inherit (cfg) kmsconSettings;
  inherit (kmsconSettings) terminalIn stageTwoSystemctl moduleLoadingUnit;
  kmsconAfterModuleLoading = terminalIn "stageTwoStartup" == "kmscon";
  unitsToWaitFor = lib.optional (
    terminalIn "stageTwoModuleLoading" == "virtual-terminal"
  ) moduleLoadingUnit;
  followsInitrdViewer = terminalIn "initrdStartup" == "virtual-terminal";
in
{
  config = lib.mkIf (cfg.enable && kmsconAfterModuleLoading) {
    systemd.services = {
      bootvine = lib.mkMerge [
        (kmsconSettings.kmsconBootService {
          systemctl = stageTwoSystemctl;
          inherit unitsToWaitFor;
        })
        (lib.mkIf followsInitrdViewer { serviceConfig.TTYReset = false; })
      ];
      bootvine-kmscon-takeover = lib.mkIf (config.boot.initrd.enable && followsInitrdViewer) {
        description = "Restart bootvine inside kmscon";
        wantedBy = [ "sysinit.target" ];
        after = unitsToWaitFor;
        before = [ "display-manager.service" ];
        unitConfig.DefaultDependencies = false;
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
          ExecCondition = "${lib.getExe cfg.package} boot-in-progress";
          ExecStart = "${stageTwoSystemctl} --no-block restart bootvine.service";
        };
      };
    };
  };
}
