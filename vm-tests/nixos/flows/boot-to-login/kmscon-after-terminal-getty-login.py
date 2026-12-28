recording = ScreenRecording(machine)
machine.start()
recording.start()

retry(lambda _: main_process_name("bootvine-virtual-terminal") == "bootvine", timeout_seconds=60)
assert_bootvine_in_front()
machine.wait_for_text("Slow graphics driver")
machine.screenshot("virtual-terminal-initrd")
release_unit("slow-graphics-driver")

retry(lambda _: main_process_name("bootvine") == "kmscon", timeout_seconds=60)
assert_bootvine_in_front()
assert "leaving the last frame in front" in bootvine_journal(), "the first viewer gave the console away"
machine.wait_for_text("Slow hardware probe")
machine.screenshot("kmscon-initrd")
assert "Slow graphics driver" not in terminal_text(f"tty{BOOTVINE_TERMINAL}"), "the first viewer's frame stayed in the text of the virtual terminal"
assert_kmscon_loaded_font("JetBrainsMono NFM")
assert_glyph_tier("NerdFont")
release_unit("initrd-hardware-probe")
machine.switch_root()

assert_bootvine_in_front()
machine.screenshot("kmscon-stage-2")

wait_for_unit_state("bootvine", "inactive", timeout_seconds=60)
journal = bootvine_journal()
print(journal)
assert "handing the console over" in journal, "never handed the console over"
first_frame_hosts = logged_field_values("drew the first frame", "HOST")
assert first_frame_hosts == ["virtual-terminal", "hosted-terminal"], f"other viewers drew: {first_frame_hosts}"
assert "cleared the earlier viewer's frame" in journal, "the kmscon viewer never logged clearing the old frame"
assert foreground_terminal() != f"tty{BOOTVINE_TERMINAL}", "kmscon kept the console without a display manager"
machine.wait_until_tty_matches("1", "login: ")
assert_start_after_boot_skipped("systemctl start sysinit.target")

machine.succeed("systemctl poweroff --no-block")
wait_for_unit_state("sample-database", "deactivating", timeout_seconds=60)
retry(lambda _: main_process_name("bootvine-shutdown") == "kmscon", timeout_seconds=60)
assert_bootvine_in_front()
machine.wait_for_text("sample-database")
machine.screenshot("kmscon-shutdown")
release_unit("sample-database")
machine.wait_for_shutdown()
recording.stop()
