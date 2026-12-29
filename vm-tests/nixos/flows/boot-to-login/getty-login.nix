{ pkgs, ... }:
{
  imports = [ ../../features/initrd-shell.nix ];

  bootvineCheck.unitHolds = {
    initrd-hardware-probe = "initrd-start";
    sample-database = "stop";
  };

  users.users.sample-user = {
    uid = 1000;
    linger = true;
  };
  systemd.user.services.sample-user-sync = {
    description = "Sample user sync";
    wantedBy = [ "default.target" ];
    unitConfig.ConditionUser = "sample-user";
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = "${pkgs.coreutils}/bin/true";
      ExecStop = "/bin/sh -c 'until [ -e /run/release-sample-user-sync ]; do sleep 0.1; done'";
    };
  };
  systemd.services.backdoor.before = [ "user@1000.service" ];
}
