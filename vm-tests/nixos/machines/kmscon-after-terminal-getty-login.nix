{
  imports = [ ./kmscon-getty-login.nix ];

  services.bootvine.initrd.kmscon.virtualTerminalUntilReady = true;
}
