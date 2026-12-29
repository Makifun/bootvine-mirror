use crate::{
    boot_feed::BootTracker,
    systemd_terms::{BootChange, SystemdManagerStage},
};

impl BootTracker {
    pub(crate) fn boot_finished(&self) -> Vec<BootChange> {
        (self.stage == SystemdManagerStage::Userspace)
            .then_some(BootChange::BootFinished)
            .into_iter()
            .collect()
    }
}
