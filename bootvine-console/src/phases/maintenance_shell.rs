use std::{
    io::{self, Write},
    time::Duration,
};

use bootvine_screen::screen_components::{
    component::Viewed,
    screen_application::{BootWatch, ScreenView},
};
use bootvine_service_manager::{boot_timeline::BootTimeline, service_manager::ServiceManager};
use crossterm::{
    cursor::{MoveTo, Show},
    execute,
    style::ResetColor,
    terminal::{Clear, ClearType, size},
};
use ratatui::{
    backend::CrosstermBackend,
    buffer::Buffer,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    widgets::Widget,
};

use crate::console_session::screen_loop::overwrite_every_cell;

const ROWS_LEFT_FOR_SHELL: u16 = 8;

pub(crate) fn print_shell_summary<Timeline: BootTimeline<Manager: ServiceManager>>(
    model: &BootWatch<Timeline>,
    now: Duration,
) -> io::Result<()> {
    let ScreenView::ShellSummary(summary) = model.view(now) else {
        return Ok(());
    };
    let (columns, rows) = size()?;
    let [summary_room, _] = Rect::new(0, 0, columns, rows)
        .layout(&Layout::vertical([Fill(1), Length(ROWS_LEFT_FOR_SHELL)]));
    let [area, _] = summary_room.layout(&Layout::vertical([Length(summary.height()), Fill(1)]));
    let mut printed = Buffer::empty(area);
    summary.render(area, &mut printed);
    model
        .console_claim
        .console_look
        .console_palette
        .fit_frame(&mut printed);
    let mut console = io::stdout();
    execute!(console, Clear(ClearType::All), MoveTo(0, 0))?;
    overwrite_every_cell(&mut CrosstermBackend::new(io::stdout()), &printed)?;
    execute!(console, ResetColor, MoveTo(0, area.height + 1), Show)?;
    console.flush()
}
