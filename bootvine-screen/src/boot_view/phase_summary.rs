use std::time::Duration;

use bootvine_service_manager::boot_timeline::BootTimeline;
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::Stylize,
    text::{Line, Span},
    widgets::Widget,
};
use ratatui_widgets::table::{Row, Table};

use super::{
    RUNNING_ELAPSED,
    screen_spacing::{COLUMN_GAP_WIDTH, TEXT_ROW_HEIGHT, text_width},
    unit_count,
    unit_tree::{Columns, TIMEOUT_HEADER, TreeConnectors, UnitLabels},
};
use crate::{
    boot_model::{BootTracker, BootvineOwnPhase, BootvinePhase, Root, RunEnding},
    screen_glyphs::Glyphs,
    screen_settings::color_scheme::Colors,
};

const AWAITING_MANAGER: &str = "waiting for the system manager";

pub(crate) struct PhaseSummary<'a, Timeline: BootTimeline> {
    pub state: &'a BootTracker<Timeline>,
    pub now: Duration,
    pub colors: &'a Colors,
    pub glyphs: &'a Glyphs,
}

pub(crate) struct CurrentPhaseRow {
    pub label: Line<'static>,
    pub kind: Line<'static>,
    pub description: Span<'static>,
    pub elapsed: Line<'static>,
}

impl<Timeline: BootTimeline> PhaseSummary<'_, Timeline> {
    pub(crate) fn height(&self) -> u16 {
        u16::try_from(self.state.finished_phases.len())
            .expect("a boot passes fewer phases than a terminal has rows")
            + TEXT_ROW_HEIGHT
    }

    fn finished_phase_cells(&self) -> Vec<FinishedPhaseCells> {
        let connectors = TreeConnectors::from(self.glyphs.tree);
        self.state
            .finished_phases
            .iter()
            .map(|finished_phase| FinishedPhaseCells {
                branch: connectors
                    .branch
                    .trim_end()
                    .to_owned()
                    .fg(self.colors.structure),
                label: finished_phase.phase.to_string().fg(self.colors.text),
                kind: format!(
                    "{}Phase",
                    self.glyphs.icons.shown(
                        BootTracker::<Timeline>::bootvine_phase_drawing(finished_phase.phase)
                            .nerd_icon
                    )
                )
                .fg(self.colors.muted),
                description: Span::default(),
                took: RUNNING_ELAPSED
                    .unsigned_duration_to_string(
                        &finished_phase
                            .reached_at
                            .checked_sub(finished_phase.started_at)
                            .expect("reported timestamps are kept at or after the origin"),
                    )
                    .fg(self.colors.finished),
                units: format!(" ({}", unit_count(finished_phase.finished_units))
                    .fg(self.colors.text),
                failed: if finished_phase.failed_units > 0 {
                    format!(
                        ", {} {} failed",
                        self.glyphs.failed, finished_phase.failed_units
                    )
                    .fg(self.colors.failed)
                    .bold()
                } else {
                    Span::default()
                },
                units_end: ")".fg(self.colors.text),
            })
            .collect()
    }

    pub(crate) fn current_phase(&self) -> CurrentPhaseRow {
        let started_at = self.state.phase_started_at();
        let shown_until = match self.state.run_ending {
            RunEnding::ManagerExited { at } => at.max(started_at),
            RunEnding::Ongoing | RunEnding::BootFinished | RunEnding::ViewerDenied => self.now,
        };
        let elapsed = RUNNING_ELAPSED.unsigned_duration_to_string(
            &shown_until
                .checked_sub(started_at)
                .expect("the screen clock never runs behind a reported timestamp"),
        );
        let description = match (self.state.phase, self.state.run_ending) {
            (_, RunEnding::ManagerExited { .. }) => {
                format!("Handing over to {}", self.state.shutdown_successor)
            }
            (
                BootvinePhase::OfBootvine(BootvineOwnPhase::ConsoleHandover),
                RunEnding::Ongoing | RunEnding::BootFinished | RunEnding::ViewerDenied,
            ) => format!(
                "Handing the console to {}",
                self.state
                    .started_display_manager()
                    .map_or_else(|| "the login prompt".to_owned(), ToString::to_string)
            ),
            (
                BootvinePhase::OfTimeline(_),
                RunEnding::Ongoing | RunEnding::BootFinished | RunEnding::ViewerDenied,
            ) => String::new(),
        };
        CurrentPhaseRow {
            label: Line::from(vec![
                TreeConnectors::from(self.glyphs.tree)
                    .last_branch
                    .fg(self.colors.structure),
                self.state.phase.to_string().fg(self.colors.running).bold(),
                if self.state.root == Root::Unresolved {
                    format!(" {} {AWAITING_MANAGER}", self.glyphs.separator).fg(self.colors.running)
                } else {
                    Span::default()
                },
            ]),
            kind: Line::from(format!(
                "{}Phase",
                self.glyphs
                    .icons
                    .shown(self.state.phase_drawing().nerd_icon)
            ))
            .fg(self.colors.muted),
            description: description.fg(self.colors.muted),
            elapsed: Line::from(elapsed).fg(self.colors.running).right_aligned(),
        }
    }
}

impl<Timeline: BootTimeline> PhaseSummary<'_, Timeline> {
    pub(crate) fn column_names(&self, columns: &Columns, unit_labels: UnitLabels) -> Row<'static> {
        let column_name = |name: &'static str| Line::from(name).fg(self.colors.muted);
        let phase_indent = text_width(&TreeConnectors::from(self.glyphs.tree).branch);
        let phase_name_width = usize::from(match unit_labels {
            UnitLabels::StartingAt(unit_label_column) => {
                unit_label_column.max(phase_indent) - phase_indent
            }
            UnitLabels::NotDrawn => 0,
        });
        let unit_name = match unit_labels {
            UnitLabels::StartingAt(_) => "Unit",
            UnitLabels::NotDrawn => "",
        };
        Row::new(columns.shown([
            Line::from(vec![
                format!(
                    "{:<phase_indent$}",
                    TreeConnectors::from(self.glyphs.tree)
                        .passing_trunk
                        .trim_end(),
                    phase_indent = usize::from(phase_indent),
                )
                .fg(self.colors.structure),
                format!("{:<phase_name_width$}{unit_name}", "Phase").fg(self.colors.muted),
            ]),
            column_name("Kind"),
            column_name("State"),
            column_name("Description"),
            column_name("Running").right_aligned(),
            column_name(TIMEOUT_HEADER).right_aligned(),
        ]))
    }

    pub(crate) fn finished_phase_rows(&self, columns: &Columns) -> Vec<Row<'static>> {
        self.finished_phase_cells()
            .into_iter()
            .map(|cells| {
                Row::new(columns.shown([
                    Line::from(vec![
                        cells.branch,
                        Span::from(" "),
                        cells.label,
                        cells.units,
                        cells.failed,
                        cells.units_end,
                    ]),
                    Line::from(cells.kind),
                    Line::default(),
                    Line::from(
                        Span::styled(
                            columns.fitted_description(
                                &cells.description.content,
                                self.glyphs.ellipsis,
                            ),
                            cells.description.style,
                        ),
                    ),
                    Line::from(cells.took).right_aligned(),
                    Line::default(),
                ]))
            })
            .collect()
    }

    pub(crate) fn render_in_tree_columns(
        self,
        area: Rect,
        buf: &mut Buffer,
        columns: &Columns,
        unit_labels: UnitLabels,
    ) {
        Table::new(
            self.finished_phase_rows(columns),
            columns.constraints.clone(),
        )
        .header(self.column_names(columns, unit_labels))
        .column_spacing(COLUMN_GAP_WIDTH)
        .render(area, buf);
    }
}

struct FinishedPhaseCells {
    branch: Span<'static>,
    label: Span<'static>,
    units: Span<'static>,
    failed: Span<'static>,
    units_end: Span<'static>,
    kind: Span<'static>,
    description: Span<'static>,
    took: Span<'static>,
}
