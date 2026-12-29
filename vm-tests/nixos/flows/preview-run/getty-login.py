def wait_for_finished_boot():
    machine.wait_for_unit("default.target")
    wait_for_viewer_state("inactive")
    machine.wait_until_tty_matches("1", "login: ")


machine.start(allow_reboot=True)
wait_for_finished_boot()

with subtest("the boot replays in a terminal with the phases it went through"):
    machine.succeed(
        "script -qec 'stty rows 50 cols 160; bootvine preview boot --speed 20 --hold 200ms' /tmp/preview-boot < /dev/null"
    )
    replayed_boot = machine.succeed("cat /tmp/preview-boot")
    assert "Initrd" in replayed_boot, "the replay shows no initrd phase"
    assert "Stage 2" in replayed_boot, "the replay shows no stage 2 phase"
    assert "sample-database" in replayed_boot, "the replay shows no unit of this boot"

with subtest("a shutdown cannot be replayed before the machine has shut down once"):
    machine.fail("script -qec 'bootvine preview shutdown' /tmp/preview-without-shutdown < /dev/null")

machine.reboot()
wait_for_finished_boot()

with subtest("the earlier shutdown replays on the console and gives the terminal back"):
    foreground_before = foreground_terminal()
    status_output_before = manager_show_status()
    machine.succeed("bootvine preview shutdown --on-console < /dev/null >&2")
    journal = bootvine_journal()
    assert "taking the console for the shutdown" in journal, "the preview did not take the console"
    assert "replaying a logged run" in journal, "the preview replayed nothing"
    assert foreground_terminal() == foreground_before, "the preview did not return to the earlier terminal"
    assert manager_show_status() == status_output_before, "the status output was not restored"
    assert console_level() != "1", "the kernel level was not restored"
