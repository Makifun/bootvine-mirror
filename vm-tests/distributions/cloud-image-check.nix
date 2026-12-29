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
  expectedReportLines,
  enteredPhases,
}:
let
  installMedia = "/run/bootvine-install";
  reportStart = "=== bootvine ${distribution} report ===";
  reportEnd = "=== end of bootvine ${distribution} report ===";
  phasesStart = "--- phases entered";
  phasesEnd = "--- end of phases entered";
  bootvineOwnPhase = "Hand-over";
  expectedPhases = pkgs.writeText "expected-phases" (lib.concatLines enteredPhases);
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
      ++ [ "echo 'bootvine check: installed, powering off' > /dev/ttyS0" ];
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
  bootImage = logFile: ''
    timeout 600 qemu-system-x86_64 \
      -enable-kvm -m 2048 -smp 2 -display none -no-reboot -nic none \
      -serial file:${logFile} \
      -drive file=disk.qcow2,if=virtio \
      -drive file=seed.iso,media=cdrom,readonly=on \
      -drive file=bootvine.iso,media=cdrom,readonly=on \
      || { tail -n 80 ${logFile}; exit 1; }
  '';
in
pkgs.runCommand "${distribution}-check"
  {
    nativeBuildInputs = [
      pkgs.qemu_kvm
      pkgs.xorriso
    ];
    requiredSystemFeatures = [ "kvm" ];
  }
  ''
    mkdir seed install-media
    cp ${cloudInitUserData} seed/user-data
    cp ${cloudInitMetaData} seed/meta-data
    xorriso -as mkisofs -R -J -V cidata -o seed.iso seed
    install -m755 ${lib.getExe staticBootvine} install-media/bootvine
    install -m755 ${reportHealth} install-media/report-health
    xorriso -as mkisofs -R -J -V BOOTVINE -o bootvine.iso install-media
    qemu-img create -f qcow2 -b ${cloudImage} -F qcow2 disk.qcow2 20G
    ${bootImage "install.log"}
    ${bootImage "boot.log"}
    tr -d '\r' < boot.log | sed -n '/${reportStart}/,/${reportEnd}/p' > report.txt
    cat report.txt
    mkdir -p $out
    cp install.log boot.log report.txt $out/
    grep -q "${reportEnd}" report.txt
    grep -q "health exit status: 0" report.txt
    ${lib.concatMapStringsSep "\n    " (
      expectedLine: "grep -q -- ${lib.escapeShellArg expectedLine} report.txt"
    ) expectedReportLines}
    sed -n '/^${phasesStart}$/,/^${phasesEnd}$/p' report.txt \
      | grep -v -x -e '${phasesStart}' -e '${phasesEnd}' -e '${bootvineOwnPhase}' > entered-phases.txt
    diff -u ${expectedPhases} entered-phases.txt
  ''
