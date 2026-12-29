use bootvine_screen::boot_model::Phase;

use crate::{boot_feed::BootTracker, systemd_terms::BootChange};

impl BootTracker {
    pub(crate) fn boot_finished(&self) -> Vec<BootChange> {
        matches!(
            self.phase,
            Phase::StageTwoModuleLoading | Phase::StageTwoStartup
        )
        .then_some(BootChange::BootFinished)
        .into_iter()
        .collect()
    }
}
