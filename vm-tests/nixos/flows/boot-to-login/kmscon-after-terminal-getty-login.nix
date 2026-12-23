{
  imports = [ ../../features/initrd-shell.nix ];

  bootvineCheck.unitHolds = {
    slow-graphics-driver = "initrd-start";
    initrd-hardware-probe = "initrd-start";
    sample-database = "stop";
  };

  boot.initrd.systemd.services.slow-graphics-driver = {
    description = "Slow graphics driver";
    wantedBy = [ "sysinit.target" ];
    before = [ "bootvine.service" ];
    unitConfig.DefaultDependencies = false;
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
    };
  };
}
