use std::time::Duration;

use bootvine_service_manager::service_manager::ServiceManager;

use crate::boot_model::{BootTracker, Phase, Root};

impl<Manager: ServiceManager> BootTracker<Manager> {
    pub fn switch_root(&mut self, at: Duration) {
        self.finish_phase(at, Phase::RealRootSwitch);
        self.finished_units_in_earlier_roots += self.finished_units_in_closed_phases;
        self.finished_units_in_closed_phases = 0;
        self.root = Root::Unresolved;
        self.units.clear();
        self.jobs.clear();
    }

    pub fn connect_in_real_root(&mut self, at: Duration) {
        if self.phase == Phase::RealRootSwitch {
            self.finish_phase(at, Phase::StageTwoModuleLoading);
        }
    }
}
