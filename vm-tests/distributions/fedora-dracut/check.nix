{
  lib,
  pkgs,
  staticBootvine,
}:
let
  fedoraRelease = "45";
  fedoraCompose = "1.4";
in
import ../cloud-image-check.nix {
  inherit lib pkgs staticBootvine;
  distribution = "fedora-dracut";
  cloudImage = pkgs.fetchurl {
    url = "https://dl.fedoraproject.org/pub/fedora/linux/releases/${fedoraRelease}/Cloud/x86_64/images/Fedora-Cloud-Base-Generic-${fedoraRelease}-${fedoraCompose}.x86_64.qcow2";
    sha256 = "50bdc5e70f6a24f540932d15411c1c6ae9fcfa40fb990d876d83c5cc823b2ad0";
  };
  initrdGenerator = "dracut";
  writeFiles = [
    {
      path = "/etc/dracut.conf.d/hostonly-cmdline.conf";
      content = ''
        hostonly_cmdline="yes"
      '';
    }
  ];
  setupCommands = [
    "grubby --update-kernel=ALL --args=console=tty0"
    "dracut --force"
  ];
  reportCommands = [
    "journalctl -b -o cat -u dracut-cmdline-ask.service"
    "ps -eZ | grep bootvine"
  ];
  expectedReportPatterns = [
    "this boot's initrd ran bootvine"
    "every unit in the initramfs that reads the console runs before bootvine"
    "Finished dracut-cmdline-ask.service"
    "unconfined_service_t.* bootvine$"
  ];
  enteredPhases = import ../dracut-initrd-phases.nix ++ [
    "Userspace: systemd-modules-load"
    "Userspace"
  ];
}
