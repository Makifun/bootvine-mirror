{
  lib,
  pkgs,
  staticBootvine,
}:
let
  archBuild = "20261215.640028";
in
import ../cloud-image-check.nix {
  inherit lib pkgs staticBootvine;
  distribution = "arch-mkinitcpio";
  cloudImage = pkgs.fetchurl {
    url = "https://geo.mirror.pkgbuild.com/images/v${archBuild}/Arch-Linux-x86_64-cloudimg-${archBuild}.qcow2";
    sha256 = "3de1de012f79d1a1f7b06be245563f37074f02502361016419e3dcb35e64cb29";
  };
  initrdGenerator = "mkinitcpio";
  bootCommands = [ "systemctl mask --now systemd-time-wait-sync.service" ];
  setupCommands = [
    "sed -i -E '/^HOOKS=/{s/\\budev\\b/systemd/; s/\\bsystemd\\b/systemd sd-bootvine/}' /etc/mkinitcpio.conf"
    "mkinitcpio -P"
    "sed -i -E 's/^GRUB_CMDLINE_LINUX_DEFAULT=\"(.*)\"/GRUB_CMDLINE_LINUX_DEFAULT=\"\\1 console=tty0\"/' /etc/default/grub"
    "grub-mkconfig -o /boot/grub/grub.cfg"
  ];
  reportCommands = [ "grep ^HOOKS= /etc/mkinitcpio.conf" ];
  expectedReportPatterns = [
    "this boot's initrd ran bootvine"
    "systemd sd-bootvine"
  ];
  enteredPhases = [
    "Initrd"
    "Switch root"
    "Userspace: systemd-modules-load"
    "Userspace"
  ];
}
