use bootvine_service_manager::service_manager::ServiceManager;

use crate::{
    boot_model::{
        BootProgress, BootTracker, BootvineUnitProgress, JobProgress, Phase, Root, RunEnding,
    },
    phases::console_handover::DisplayHandoff,
};

impl<Manager: ServiceManager> BootTracker<Manager> {
    #[must_use]
    pub fn progress(&self) -> BootProgress {
        let (Phase::StageTwoModuleLoading
        | Phase::StageTwoStartup
        | Phase::ConsoleHandover
        | Phase::UserSessionStartup) = self.phase
        else {
            return BootProgress::InProgress;
        };
        let root_finished = matches!(
            &self.root,
            Root::Queued(root)
                if self
                    .units
                    .get(root)
                    .is_some_and(|record| matches!(record.progress, JobProgress::Removed { .. }))
        );
        if self.run_ending == RunEnding::BootFinished || root_finished {
            BootProgress::Finished
        } else {
            BootProgress::InProgress
        }
    }

    #[must_use]
    pub fn started_display_manager(&self) -> Option<&Manager::UnitName> {
        let DisplayHandoff::ToUnit(unit) = &self.handoff else {
            return None;
        };
        match self.units.get(unit)?.activity.state.progress() {
            BootvineUnitProgress::NotStarted => None,
            BootvineUnitProgress::Starting
            | BootvineUnitProgress::Started
            | BootvineUnitProgress::Changing
            | BootvineUnitProgress::Failed => Some(unit),
        }
    }
}
