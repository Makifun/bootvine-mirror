{
  imports = [ ./kmscon-getty-login.nix ];

  services.bootvine.phases.initrdModuleLoading.terminal = "virtual-terminal";
}
