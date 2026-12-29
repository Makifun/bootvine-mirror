use std::time::Duration;

use derive_where::derive_where;

use crate::{boot_change::BootChange, service_manager::UnitVocabulary};

#[derive_where(Clone, Debug, PartialEq)]
pub struct ReplayedStep<Manager: UnitVocabulary> {
    pub at: Duration,
    pub changes: Vec<BootChange<Manager>>,
}

#[derive_where(Clone, Debug, PartialEq)]
pub struct ReplayedRun<Manager: UnitVocabulary> {
    pub starting_stage: Manager::ManagerStage,
    pub started_at: Duration,
    pub opening_changes: Vec<BootChange<Manager>>,
    pub steps: Vec<ReplayedStep<Manager>>,
}

impl<Manager: UnitVocabulary> ReplayedRun<Manager> {
    #[must_use]
    pub fn ended_at(&self) -> Duration {
        self.steps
            .last()
            .map_or(self.started_at, |last_step| last_step.at)
    }
}
