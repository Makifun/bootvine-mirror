import datetime
import re
import shlex

BOOT_TIMEOUT = datetime.timedelta(minutes=10)

guest = create_machine(
    shlex.join(
        [
            QEMU_SYSTEM,
            "-enable-kvm",
            "-m",
            "1024",
            "-no-reboot",
            "-kernel",
            f"{ALPINE_BOOT_FILES}/vmlinuz-virt",
            "-initrd",
            f"{ALPINE_BOOT_FILES}/initramfs-virt",
            "-append",
            KERNEL_ARGUMENTS,
            "-drive",
            f"file={ALPINE_ISO},media=cdrom,index=2,readonly=on",
            "-drive",
            f"file={OVERLAY_ISO},media=cdrom,index=3,readonly=on",
        ]
    ),
    name="alpine-openrc",
)

with subtest("the viewer runs until the default runlevel is reached"):
    guest.start()
    guest.wait_for_console_text(re.escape(SCREEN_END), timeout=BOOT_TIMEOUT)
    screen_rows = lines_between(guest.get_console_log().splitlines(), SCREEN_START, SCREEN_END)
    guest.wait_for_shutdown()

with subtest("the last screen names the OpenRC phase and the failed service"):
    last_screen = "\n".join(screen_rows)
    t.assertIn("Runlevels", last_screen)
    t.assertIn("broken-example", last_screen)
