{
  lib,
  pkgs,
  staticBootvine,
}:
let
  alpineVersion = "3.24.4";
  alpineIso = pkgs.fetchurl {
    url = "https://dl-cdn.alpinelinux.org/alpine/v${lib.versions.majorMinor alpineVersion}/releases/x86_64/alpine-virt-${alpineVersion}-x86_64.iso";
    sha256 = "157d353f8e54252cad2d9812a0d56bb7fa2231fc154a110e1d180d7480ef8b4f";
  };
  kernelArguments = lib.concatStringsSep " " [
    "modules=loop,squashfs,sd-mod,usb-storage"
    "console=ttyS0"
    "apkovl=/dev/sr1:iso9660:bootvine.apkovl.tar.gz"
  ];
  alpineBootFiles = pkgs.runCommand "alpine-boot-files" { nativeBuildInputs = [ pkgs.libarchive ]; } ''
    mkdir -p $out
    bsdtar -xf ${alpineIso} -C $out --strip-components=1 boot/vmlinuz-virt boot/initramfs-virt
  '';
  overlayIso = pkgs.runCommand "alpine-bootvine-overlay.iso" { nativeBuildInputs = [ pkgs.xorriso ]; } ''
    mkdir -p overlay/etc/init.d overlay/etc/local.d overlay/etc/apk overlay/usr/local/bin
    mkdir -p overlay/etc/runlevels/sysinit overlay/etc/runlevels/default overlay-disk
    install -m755 ${staticBootvine}/bin/bootvine overlay/usr/local/bin/bootvine
    sed 's|/usr/bin/bootvine|/usr/local/bin/bootvine|g' ${../../../bootvine-openrc/system-files/openrc/bootvine} \
      > overlay/etc/init.d/bootvine
    chmod 755 overlay/etc/init.d/bootvine
    install -m755 ${./broken-example} overlay/etc/init.d/broken-example
    install -m755 ${./capture-screen.start} overlay/etc/local.d/capture-screen.start
    ln -s /etc/init.d/bootvine overlay/etc/runlevels/sysinit/bootvine
    ln -s /etc/init.d/broken-example overlay/etc/runlevels/default/broken-example
    ln -s /etc/init.d/local overlay/etc/runlevels/default/local
    echo alpine-base > overlay/etc/apk/world
    touch overlay/etc/.default_boot_services
    tar -C overlay --owner=0 --group=0 -czf overlay-disk/bootvine.apkovl.tar.gz etc usr
    xorriso -as mkisofs -R -o $out overlay-disk
  '';
  scriptOf = lib.concatMapStringsSep "\n\n" builtins.readFile;
in
pkgs.testers.runNixOSTest {
  name = "bootvine-alpine-openrc";
  globalTimeout = 900;
  nodes = { };

  testScript = ''
    QEMU_SYSTEM = "${pkgs.qemu_kvm}/bin/qemu-system-x86_64"
    ALPINE_ISO = "${alpineIso}"
    ALPINE_BOOT_FILES = "${alpineBootFiles}"
    OVERLAY_ISO = "${overlayIso}"
    KERNEL_ARGUMENTS = ${builtins.toJSON kernelArguments}
    SCREEN_START = "=== bootvine screen ==="
    SCREEN_END = "=== end of bootvine screen ==="

  ''
  + scriptOf [
    ../console_report.py
    ./captured_screen_flow.py
  ];
}
