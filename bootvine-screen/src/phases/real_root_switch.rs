use std::time::Duration;

use bootvine_service_manager::{
    boot_timeline::{BootTimeline, MilestoneOf},
    service_manager::UnitVocabulary,
};

use crate::boot_model::{
    BootTracker, BootvinePhase, BootvinePhaseStep, BootvineTrackedUnits, Root,
};

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    pub fn reach_milestone(&mut self, milestone: MilestoneOf<Timeline>, at: Duration) {
        if let BootvinePhase::OfTimeline(current_phase) = self.phase
            && let BootvinePhaseStep::Enters(next_phase) =
                Timeline::phase_after(current_phase, milestone)
        {
            self.finish_phase(at, BootvinePhase::OfTimeline(next_phase));
        }
        match Timeline::Manager::tracked_units_after(milestone) {
            BootvineTrackedUnits::Kept => {}
            BootvineTrackedUnits::Forgotten => {
                self.finished_units_in_earlier_roots += self.finished_units_in_closed_phases;
                self.finished_units_in_closed_phases = 0;
                self.root = Root::Unresolved;
                self.units.clear();
            }
        }
    }
}
