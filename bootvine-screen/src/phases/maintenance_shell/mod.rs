pub mod shell_handover_summary;

use std::time::Duration;

use bootvine_service_manager::service_manager::UnitVocabulary;

use crate::{
    boot_model::{BootTracker, JobProgress, JournalLines},
    screen_components::{
        screen_application::{BootWatch, Command},
        watch_progress::{WatchEnding, WatchProgress},
    },
};

pub const LATE_FAILURES_PATIENCE: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellJob {
    Queued,
    NotQueued,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellReadiness {
    Settled,
    Waiting,
}

impl<Manager: UnitVocabulary> BootTracker<Manager> {
    #[must_use]
    pub fn shell_job(&self) -> ShellJob {
        if self.shell_units.iter().any(|shell_unit| {
            self.units
                .get(shell_unit)
                .is_some_and(|record| matches!(record.progress, JobProgress::Pending(_)))
        }) {
            ShellJob::Queued
        } else {
            ShellJob::NotQueued
        }
    }

    #[must_use]
    pub fn shell_readiness(&self) -> ShellReadiness {
        match (self.shell_job(), self.journal_lines()) {
            (ShellJob::Queued, JournalLines::Complete) => ShellReadiness::Settled,
            (ShellJob::NotQueued, _) | (_, JournalLines::Awaited) => ShellReadiness::Waiting,
        }
    }
}

impl WatchProgress {
    pub fn settle_for_shell(&mut self, now: Duration) {
        *self = Self::SettlingForShell {
            deadline: now + LATE_FAILURES_PATIENCE,
        };
    }
}

impl<Manager: UnitVocabulary> BootWatch<Manager> {
    pub(crate) fn finish_when_settled(&mut self) -> Vec<Command> {
        if matches!(self.watch_progress, WatchProgress::SettlingForShell { .. })
            && self.boot_screen.boot_tracker.shell_readiness() == ShellReadiness::Settled
        {
            self.watch_progress = WatchProgress::Ended(WatchEnding::ShellTookOver);
            return vec![Command::StayInFront];
        }
        Vec::new()
    }
}
