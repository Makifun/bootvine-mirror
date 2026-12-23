use std::time::Duration;

use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::Stylize,
    text::{Line, Span},
    widgets::Widget,
};
use ratatui_widgets::table::{Row, Table};

use super::{
    ELAPSED, RUNNING_ELAPSED,
    screen_spacing::{COLUMN_GAP_WIDTH, TEXT_ROW_HEIGHT, text_width},
    unit_count,
    unit_tree::{Columns, TIMEOUT_HEADER, TreeConnectors, UnitLabels},
};
use crate::{
    boot_model::{BootProgress, BootTracker, Root, RunEnding},
    screen_glyphs::Glyphs,
    screen_settings::color_scheme::PhaseColors,
};

const AWAITING_MANAGER: &str = "waiting for the system manager";

pub(crate) struct PhaseSummary<'a> {
    pub state: &'a BootTracker,
    pub now: Duration,
    pub colors: &'a PhaseColors,
    pub glyphs: &'a Glyphs,
}

pub(crate) struct CurrentPhaseRow {
    pub label: Line<'static>,
    pub kind: Line<'static>,
    pub description: Span<'static>,
    pub elapsed: Line<'static>,
}

struct Conclusion<'a> {
    finished: &'static str,
    took: Duration,
    handed_to: &'a str,
}

impl PhaseSummary<'_> {
    pub(crate) fn height(&self) -> u16 {
        u16::try_from(self.state.finished_phases.len())
            .expect("a boot passes fewer phases than a terminal has rows")
            + TEXT_ROW_HEIGHT
    }

    fn conclusion(&self) -> Option<Conclusion<'_>> {
        if let RunEnding::ManagerExited { at } = self.state.run_ending {
            return Some(Conclusion {
                finished: "Shutdown",
                took: at
                    .checked_sub(self.state.origin)
                    .expect("reported timestamps are kept at or after the origin"),
                handed_to: &self.state.shutdown_successor,
            });
        }
        (self.state.progress() == BootProgress::Finished).then(|| Conclusion {
            finished: "Boot",
            took: self
                .now
                .checked_sub(self.state.origin)
                .expect("the screen clock never runs behind a reported timestamp"),
            handed_to: self
                .state
                .started_display_manager()
                .unwrap_or("the console"),
        })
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
                    .fg(self.colors.branches),
                label: finished_phase.phase.label().fg(self.colors.finished_label),
                kind: format!(
                    "{}Phase",
                    self.glyphs.icons.phase_icon(finished_phase.phase)
                )
                .fg(self.colors.description),
                description: finished_phase
                    .phase
                    .description()
                    .fg(self.colors.description),
                took: RUNNING_ELAPSED
                    .unsigned_duration_to_string(
                        &finished_phase
                            .reached_at
                            .checked_sub(finished_phase.started_at)
                            .expect("reported timestamps are kept at or after the origin"),
                    )
                    .fg(self.colors.finished_time),
                units: format!(" ({}", unit_count(finished_phase.finished_units))
                    .fg(self.colors.unit_count),
                failed: if finished_phase.failed_units > 0 {
                    format!(
                        ", {} {} failed",
                        self.glyphs.failed, finished_phase.failed_units
                    )
                    .fg(self.colors.failed_count)
                    .bold()
                } else {
                    Span::default()
                },
                units_end: ")".fg(self.colors.unit_count),
            })
            .collect()
    }

    fn concluded_phase(&self, conclusion: &Conclusion) -> Line<'static> {
        Line::from(vec![
            TreeConnectors::from(self.glyphs.tree)
                .last_branch
                .fg(self.colors.branches),
            format!(
                "{} {} finished in {}",
                self.glyphs.phase_done_mark,
                conclusion.finished,
                ELAPSED.unsigned_duration_to_string(&conclusion.took)
            )
            .fg(self.colors.finished_time)
            .bold(),
            format!(
                " {} handing over to {}",
                self.glyphs.separator, conclusion.handed_to
            )
            .fg(self.colors.current),
        ])
    }

    pub(crate) fn current_phase(&self) -> CurrentPhaseRow {
        if let Some(conclusion) = self.conclusion() {
            return CurrentPhaseRow {
                label: self.concluded_phase(&conclusion),
                kind: Line::default(),
                description: Span::default(),
                elapsed: Line::default(),
            };
        }
        let started_at = self.state.phase_started_at();
        let elapsed = RUNNING_ELAPSED.unsigned_duration_to_string(
            &self
                .now
                .checked_sub(started_at)
                .expect("the screen clock never runs behind a reported timestamp"),
        );
        CurrentPhaseRow {
            label: Line::from(vec![
                TreeConnectors::from(self.glyphs.tree)
                    .last_branch
                    .fg(self.colors.branches),
                self.state.phase.label().fg(self.colors.current).bold(),
                if self.state.root == Root::Unresolved {
                    format!(" {} {AWAITING_MANAGER}", self.glyphs.separator).fg(self.colors.current)
                } else {
                    Span::default()
                },
            ]),
            kind: Line::from(format!(
                "{}Phase",
                self.glyphs.icons.phase_icon(self.state.phase)
            ))
            .fg(self.colors.description),
            description: self.state.phase.description().fg(self.colors.description),
            elapsed: Line::from(elapsed).fg(self.colors.current).right_aligned(),
        }
    }
}

impl PhaseSummary<'_> {
    pub(crate) fn column_names(&self, columns: &Columns, unit_labels: UnitLabels) -> Row<'static> {
        let column_name = |name: &'static str| Line::from(name).fg(self.colors.description);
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
                .fg(self.colors.branches),
                format!("{:<phase_name_width$}{unit_name}", "Phase").fg(self.colors.description),
            ]),
            column_name("Kind"),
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
