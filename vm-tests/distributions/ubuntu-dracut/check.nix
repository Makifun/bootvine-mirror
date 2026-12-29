{
  lib,
  pkgs,
  staticBootvine,
}:
let
  ubuntuRelease = "26.04";
  ubuntuBuild = "20261212";
in
import ../cloud-image-check.nix {
  inherit lib pkgs staticBootvine;
  distribution = "ubuntu-dracut";
  cloudImage = pkgs.fetchurl {
    url = "https://cloud-images.ubuntu.com/releases/${ubuntuRelease}/release-${ubuntuBuild}/ubuntu-${ubuntuRelease}-server-cloudimg-amd64.img";
    sha256 = "3deac6366b7ab3a2f0c60e96292362ec707ea245c8a5d3cbdff02f5afaa6f1c0";
  };
  initrdGenerator = "dracut";
  writeFiles = [
    {
      path = "/etc/default/grub.d/99-bootvine-console.cfg";
      content = ''
        GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT console=tty0"
      '';
    }
  ];
  setupCommands = [
    "update-grub"
    "dracut --force"
  ];
  expectedReportPatterns = [ "this boot's initrd ran bootvine" ];
  enteredPhases = import ../dracut-initrd-phases.nix ++ [
    "Userspace: systemd-modules-load"
    "Userspace"
  ];
}
