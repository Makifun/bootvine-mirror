def lines_between(console_lines: list[str], start_marker: str, end_marker: str) -> list[str]:
    start_position = next(
        position
        for position, console_line in enumerate(console_lines)
        if console_line.endswith(start_marker)
    )
    end_position = console_lines.index(end_marker, start_position)
    return console_lines[start_position + 1 : end_position]
