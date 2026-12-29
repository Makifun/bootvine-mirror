{
  config,
  lib,
  ...
}:
let
  cfg = config.services.bootvine;
  inherit (cfg) kmsconSettings;
in
{
  config = lib.mkIf (cfg.enable && kmsconSettings.terminalIn "systemShutdown" == "kmscon") {
    systemd.services = {
      bootvine-shutdown = kmsconSettings.kmsconService [ "--shutdown" ];
      bootvine-preview-shutdown = lib.recursiveUpdate (kmsconSettings.kmsconService [
        "preview"
        "shutdown"
      ]) { unitConfig.SurviveFinalKillSignal = false; };
    };
  };
}
