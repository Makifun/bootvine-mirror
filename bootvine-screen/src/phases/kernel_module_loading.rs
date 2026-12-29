use std::time::Duration;

use bootvine_service_manager::boot_timeline::BootTimeline;

use crate::boot_model::{
    BootTracker, BootvinePhase, BootvinePhaseStep, BootvineUnitMilestone, BootvineUnitProgress,
    BootvineUnitStatus, Root, RunEnding, TransitionTime, UnitRecord,
};

enum ModuleLoadingProgress {
    Loading,
    SettledAt(Duration),
    SettledBeforeWatching,
}

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    fn loader_progress(&self, loader: &UnitRecord<Timeline>) -> ModuleLoadingProgress {
        match (
            BootvineUnitStatus::from(loader),
            loader.activity.state.progress(),
        ) {
            (BootvineUnitStatus::Waiting | BootvineUnitStatus::Running { .. }, _)
            | (BootvineUnitStatus::NoJob, BootvineUnitProgress::Starting) => {
                ModuleLoadingProgress::Loading
            }
            (BootvineUnitStatus::Finished { at, .. }, _) => ModuleLoadingProgress::SettledAt(at),
            (BootvineUnitStatus::Failed(_), _) => {
                ModuleLoadingProgress::SettledAt(self.latest_report)
            }
            (
                BootvineUnitStatus::NoJob,
                BootvineUnitProgress::Started
                | BootvineUnitProgress::Changing
                | BootvineUnitProgress::Failed,
            ) => match loader.activity.active_enter {
                TransitionTime::At(entered_at) => ModuleLoadingProgress::SettledAt(entered_at),
                TransitionTime::Unreported => ModuleLoadingProgress::SettledBeforeWatching,
            },
            (BootvineUnitStatus::NoJob, BootvineUnitProgress::NotStarted) => {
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

    pub(crate) fn follow_unit_milestones(&mut self) {
        self.unit_milestones
            .clone()
            .into_iter()
            .for_each(|unit_milestone| self.follow_unit_milestone(&unit_milestone));
    }

    fn follow_unit_milestone(&mut self, unit_milestone: &BootvineUnitMilestone<Timeline::Manager>) {
        let BootvinePhase::OfTimeline(current_phase) = self.phase else {
            return;
        };
        let BootvinePhaseStep::Enters(next_phase) =
            Timeline::phase_after(current_phase, unit_milestone.milestone)
        else {
            return;
        };
        let next_phase = BootvinePhase::OfTimeline(next_phase);
        let settling_progress = match self.units.get(&unit_milestone.unit) {
            Some(loader) => self.loader_progress(loader),
            None => self.progress_without_loader(),
        };
        match settling_progress {
            ModuleLoadingProgress::Loading => {}
            ModuleLoadingProgress::SettledAt(at) => self.finish_phase(at, next_phase),
            ModuleLoadingProgress::SettledBeforeWatching => {
                self.finish_phase(self.phase_started_at(), next_phase);
            }
        }
    }
}
