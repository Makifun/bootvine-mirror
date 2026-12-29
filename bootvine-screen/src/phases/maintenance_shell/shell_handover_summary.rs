use std::time::Duration;

use bootvine_service_manager::boot_timeline::BootTimeline;
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint::Length, Layout, Rect},
    widgets::Widget,
};

use crate::{
    boot_model::{BootTracker, boot_origin::BootOrigin},
    boot_view::{
        ScreenLook, failures_with_own_cause,
        phase_summary::PhaseSummary,
        screen_chrome::{Footer, Header, TotalTime},
        screen_spacing::{RULED_ROW_HEIGHT, TEXT_ROW_HEIGHT},
        unit_tree::{Columns, UnitLabels},
    },
};

pub struct ShellHandoverSummary<'a, Timeline: BootTimeline> {
    pub boot_tracker: &'a BootTracker<Timeline>,
    pub screen_look: ScreenLook,
    pub drawn_at: Duration,
    pub boot_origin: &'a BootOrigin,
}

impl<Timeline: BootTimeline> ShellHandoverSummary<'_, Timeline> {
    fn phase_summary(&self) -> PhaseSummary<'_, Timeline> {
        PhaseSummary {
            state: self.boot_tracker,
            now: self.drawn_at,
            colors: &self.screen_look.screen_colors.phases,
            glyphs: &self.screen_look.glyph_table,
        }
    }

    #[must_use]
    pub fn height(&self) -> u16 {
        TEXT_ROW_HEIGHT
            + self.phase_summary().height()
            + failures_with_own_cause(self.boot_tracker, &self.screen_look).height()
            + RULED_ROW_HEIGHT
    }
}

impl<Timeline: BootTimeline> Widget for ShellHandoverSummary<'_, Timeline> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let phase_summary = self.phase_summary();
        let failure_panel = failures_with_own_cause(self.boot_tracker, &self.screen_look);
        let failure_height = failure_panel.height();
        let [header_area, phase_area, failure_area, footer_area] =
            area.layout(&Layout::vertical([
                Length(TEXT_ROW_HEIGHT),
                Length(phase_summary.height()),
                Length(failure_height),
                Length(RULED_ROW_HEIGHT),
            ]));
        Header {
            origin: self.boot_origin,
            manager_report: String::new(),
            total: TotalTime::Shown(
                self.drawn_at
                    .checked_sub(self.boot_tracker.origin)
                    .expect("the screen clock never runs behind a reported timestamp"),
            ),
            colors: &self.screen_look.screen_colors.header,
            glyphs: &self.screen_look.glyph_table,
        }
        .render(header_area, buf);
        phase_summary.render_in_tree_columns(
            phase_area,
            buf,
            &Columns::without_units(phase_area.width),
            UnitLabels::NotDrawn,
        );
        if failure_height > 0 {
            failure_panel.render(failure_area, buf);
        }
        Footer {
            tally: self.boot_tracker.tally(),
            colors: &self.screen_look.screen_colors.footer,
            glyphs: &self.screen_look.glyph_table,
        }
        .render(footer_area, buf);
    }
}
