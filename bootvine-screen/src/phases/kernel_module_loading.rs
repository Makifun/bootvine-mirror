use std::time::Duration;

pub use bootvine_service_manager::manager_vocabulary::ModuleLoading;
use bootvine_service_manager::service_manager::UnitVocabulary;

use crate::boot_model::{
    BootTracker, BootvineUnitProgress, Phase, Root, RunEnding, TransitionTime, UnitRecord,
    UnitStatus,
};

enum ModuleLoadingProgress {
    Loading,
    SettledAt(Duration),
    SettledBeforeWatching,
}

impl<Manager: UnitVocabulary> BootTracker<Manager> {
    fn loader_progress(&self, loader: &UnitRecord<Manager>) -> ModuleLoadingProgress {
        match (UnitStatus::from(loader), loader.activity.state.progress()) {
            (UnitStatus::Waiting | UnitStatus::Running { .. }, _)
            | (UnitStatus::NoJob, BootvineUnitProgress::Starting) => ModuleLoadingProgress::Loading,
            (UnitStatus::Finished { at, .. }, _) => ModuleLoadingProgress::SettledAt(at),
            (UnitStatus::Failed(_), _) => ModuleLoadingProgress::SettledAt(self.latest_report),
            (
                UnitStatus::NoJob,
                BootvineUnitProgress::Started
                | BootvineUnitProgress::Changing
                | BootvineUnitProgress::Failed,
            ) => match loader.activity.active_enter {
                TransitionTime::At(entered_at) => ModuleLoadingProgress::SettledAt(entered_at),
                TransitionTime::Unreported => ModuleLoadingProgress::SettledBeforeWatching,
            },
            (UnitStatus::NoJob, BootvineUnitProgress::NotStarted) => self.progress_without_loader(),
        }
    }

    fn progress_without_loader(&self) -> ModuleLoadingProgress {
        if matches!(self.root, Root::Queued(_)) || self.run_ending == RunEnding::BootFinished {
            ModuleLoadingProgress::SettledBeforeWatching
        } else {
            ModuleLoadingProgress::Loading
        }
    }

    pub(crate) fn follow_module_loading(&mut self) {
        let next_phase = match self.phase {
            Phase::InitrdModuleLoading => Phase::InitrdStartup,
            Phase::StageTwoModuleLoading => Phase::StageTwoStartup,
            Phase::InitrdStartup
            | Phase::RealRootSwitch
            | Phase::StageTwoStartup
            | Phase::ConsoleHandover
            | Phase::SystemShutdown
            | Phase::UserSessionStartup => return,
        };
        let loading_progress = match &self.module_loading {
            ModuleLoading::NotTracked => ModuleLoadingProgress::SettledBeforeWatching,
            ModuleLoading::ByUnit(loader_unit) => match self.units.get(loader_unit) {
                Some(loader) => self.loader_progress(loader),
                None => self.progress_without_loader(),
            },
        };
        match loading_progress {
            ModuleLoadingProgress::Loading => {}
            ModuleLoadingProgress::SettledAt(at) => self.finish_phase(at, next_phase),
            ModuleLoadingProgress::SettledBeforeWatching => {
                self.finish_phase(self.phase_started_at(), next_phase);
            }
        }
    }
}
