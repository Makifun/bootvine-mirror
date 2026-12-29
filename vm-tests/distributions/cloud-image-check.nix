{
  lib,
  pkgs,
  staticBootvine,
  distribution,
  cloudImage,
  initrdGenerator,
  writeFiles ? [ ],
  bootCommands ? [ ],
  setupCommands,
  reportCommands ? [ ],
  expectedReportPatterns,
  enteredPhases,
}:
let
  installMedia = "/run/bootvine-install";
  installedMarker = "bootvine check: installed, powering off";
  reportStart = "=== bootvine ${distribution} report ===";
  reportEnd = "=== end of bootvine ${distribution} report ===";
  phasesStart = "--- phases entered";
  phasesEnd = "--- end of phases entered";
  reportHealth = pkgs.writeText "report-health" ''
    #!/bin/sh
    {
      echo "${reportStart}"
      bootvine health
      echo "health exit status: $?"
      echo "${phasesStart}"
      journalctl -b -o verbose --no-pager | sed -n 's/^ *NEXT_PHASE=//p'
      echo "${phasesEnd}"
      journalctl -b -o short-monotonic --no-pager -u bootvine.service
      systemctl show bootvine.service --property=ActiveState,SubState,Result,ExecMainStatus,NRestarts
      ${lib.concatStringsSep "\n      " reportCommands}
      echo "${reportEnd}"
    } > /dev/ttyS0 2>&1
    systemctl poweroff
  '';
  cloudInitUserData = pkgs.writeText "user-data" (
    "#cloud-config\n"
    + builtins.toJSON {
      bootcmd = [
        "echo 'bootvine check: cloud-init runs its boot commands' > /dev/ttyS0"
        "mkdir -p ${installMedia}"
        "mount -o ro /dev/disk/by-label/BOOTVINE ${installMedia}"
      ]
      ++ bootCommands;
      write_files = writeFiles;
      runcmd = [
        "${installMedia}/bootvine install --initrd ${initrdGenerator}"
        "install -m755 ${installMedia}/report-health /var/lib/cloud/scripts/per-boot/report-health"
      ]
      ++ setupCommands
      ++ [ "echo '${installedMarker}' > /dev/ttyS0" ];
      power_state = {
        mode = "poweroff";
        condition = true;
      };
    }
  );
  cloudInitMetaData = pkgs.writeText "meta-data" (
    builtins.toJSON {
      instance-id = "bootvine-${distribution}";
      local-hostname = "bootvine-${distribution}";
    }
  );
  seedIso = pkgs.runCommand "${distribution}-cloud-init-seed.iso" { nativeBuildInputs = [ pkgs.xorriso ]; } ''
    mkdir seed
    cp ${cloudInitUserData} seed/user-data
    cp ${cloudInitMetaData} seed/meta-data
    xorriso -as mkisofs -R -J -V cidata -o $out seed
  '';
  installMediaIso = pkgs.runCommand "${distribution}-install-media.iso" { nativeBuildInputs = [ pkgs.xorriso ]; } ''
    mkdir install-media
    install -m755 ${lib.getExe staticBootvine} install-media/bootvine
    install -m755 ${reportHealth} install-media/report-health
    xorriso -as mkisofs -R -J -V BOOTVINE -o $out install-media
  '';
  scriptOf = lib.concatMapStringsSep "\n\n" builtins.readFile;
in
pkgs.testers.runNixOSTest {
  name = "bootvine-${distribution}";
  globalTimeout = 1500;
  nodes = { };

  testScript = ''
    GUEST_NAME = ${builtins.toJSON distribution}
    QEMU_SYSTEM = "${pkgs.qemu_kvm}/bin/qemu-system-x86_64"
    QEMU_IMG = "${pkgs.qemu_kvm}/bin/qemu-img"
    CLOUD_IMAGE = "${cloudImage}"
    SEED_ISO = "${seedIso}"
    INSTALL_MEDIA_ISO = "${installMediaIso}"
    INSTALLED_MARKER = ${builtins.toJSON installedMarker}
    REPORT_START = ${builtins.toJSON reportStart}
    REPORT_END = ${builtins.toJSON reportEnd}
    PHASES_START = ${builtins.toJSON phasesStart}
    PHASES_END = ${builtins.toJSON phasesEnd}
    BOOTVINE_OWN_PHASE = "Hand-over"
    EXPECTED_REPORT_PATTERNS = ${builtins.toJSON expectedReportPatterns}
    EXPECTED_PHASES = ${builtins.toJSON enteredPhases}

  ''
  + scriptOf [
    ./console_report.py
    ./cloud_image_flow.py
  ];
}
