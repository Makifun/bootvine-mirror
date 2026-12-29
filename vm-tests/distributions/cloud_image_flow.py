import datetime
import re
import shlex
import subprocess
import tempfile
from pathlib import Path

BOOT_TIMEOUT = datetime.timedelta(minutes=10)

guest_disk = Path(tempfile.mkdtemp()) / "disk.qcow2"
subprocess.run(
    [QEMU_IMG, "create", "-f", "qcow2", "-b", CLOUD_IMAGE, "-F", "qcow2", str(guest_disk), "20G"],
    check=True,
)
guest = create_machine(
    shlex.join(
        [
            QEMU_SYSTEM,
            "-enable-kvm",
            "-m",
            "2048",
            "-smp",
            "2",
            "-no-reboot",
            "-nic",
            "none",
            "-drive",
            f"file={guest_disk},if=virtio",
            "-drive",
            f"file={SEED_ISO},media=cdrom,readonly=on",
            "-drive",
            f"file={INSTALL_MEDIA_ISO},media=cdrom,readonly=on",
        ]
    ),
    name=GUEST_NAME,
)

with subtest("cloud-init installs bootvine and rebuilds the initramfs"):
    guest.start()
    guest.wait_for_console_text(re.escape(INSTALLED_MARKER), timeout=BOOT_TIMEOUT)
    guest.wait_for_shutdown()

with subtest("the next boot reports a healthy install"):
    guest.start()
    guest.wait_for_console_text(re.escape(REPORT_END), timeout=BOOT_TIMEOUT)
    report = lines_between(guest.get_console_log().splitlines(), REPORT_START, REPORT_END)
    guest.wait_for_shutdown()
    t.assertIn("health exit status: 0", report)
    for expected_pattern in EXPECTED_REPORT_PATTERNS:
        t.assertTrue(
            any(re.search(expected_pattern, report_line) for report_line in report),
            f"no report line matches {expected_pattern!r}",
        )

with subtest("the viewer entered the phases of its timeline in order"):
    entered_phases = [
        entered_phase
        for entered_phase in lines_between(report, PHASES_START, PHASES_END)
        if entered_phase != BOOTVINE_OWN_PHASE
    ]
    t.assertEqual(entered_phases, EXPECTED_PHASES)
