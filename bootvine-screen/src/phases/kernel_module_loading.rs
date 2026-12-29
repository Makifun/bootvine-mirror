use std::time::Duration;

use crate::boot_model::{
    ActiveState, BootTracker, Phase, Root, RunEnding, TransitionTime, UnitName, UnitRecord,
    UnitStatus,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleLoading {
    ByUnit(UnitName),
    NotTracked,
}

enum ModuleLoadingProgress {
    Loading,
    SettledAt(Duration),
    SettledBeforeWatching,
}

impl BootTracker {
    fn loader_progress(&self, loader: &UnitRecord) -> ModuleLoadingProgress {
        match (UnitStatus::from(loader), loader.activity.state) {
            (UnitStatus::Waiting | UnitStatus::Running { .. }, _)
            | (UnitStatus::NoJob, ActiveState::Activating) => ModuleLoadingProgress::Loading,
            (UnitStatus::Finished { at, .. }, _) => ModuleLoadingProgress::SettledAt(at),
            (UnitStatus::Failed(_), _) => ModuleLoadingProgress::SettledAt(self.latest_report),
            (
                UnitStatus::NoJob,
                ActiveState::Active
                | ActiveState::Reloading
                | ActiveState::Deactivating
                | ActiveState::Failed,
            ) => match loader.activity.active_enter {
                TransitionTime::At(entered_at) => ModuleLoadingProgress::SettledAt(entered_at),
                TransitionTime::Unreported => ModuleLoadingProgress::SettledBeforeWatching,
            },
            (UnitStatus::NoJob, ActiveState::Inactive | ActiveState::Unknown) => {
                self.progress_without_loader()
            }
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
