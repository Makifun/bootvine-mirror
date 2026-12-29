machine.start(allow_reboot=True)
machine.wait_for_unit("default.target")
wait_for_viewer_state("inactive")
machine.reboot()
machine.wait_for_unit("default.target")
wait_for_viewer_state("inactive")

with subtest("the earlier shutdown replays inside kmscon and gives the terminal back"):
    foreground_before = foreground_terminal()
    status_output_before = manager_show_status()
    machine.succeed("bootvine preview shutdown --on-console < /dev/null >&2")
    journal = bootvine_journal()
    assert "taking the console for the shutdown" in journal, "the preview did not take the console"
    assert "replaying a logged run" in journal, "the preview replayed nothing"
    hosting_terminal = machine.succeed("journalctl -b -o cat -t kmscon --grep 'vt: using tty'")
    assert "/dev/tty12" in hosting_terminal, f"kmscon did not host the preview on tty12: {hosting_terminal}"
    assert foreground_terminal() == foreground_before, "the preview did not return to the earlier terminal"
    assert manager_show_status() == status_output_before, "the status output was not restored"
    machine.fail("pgrep -x kmscon")
