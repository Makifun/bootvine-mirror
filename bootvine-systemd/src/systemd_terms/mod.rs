mod job_id;
mod manager_instance;
mod unit_name;
mod unit_state;

use bootvine_service_manager::{boot_change, boot_phase, manager_vocabulary, unit_facts};

pub use self::{
    job_id::JobId,
    manager_instance::{BootvineUnitKey, ManagerInstance, UserId},
    unit_name::UnitName,
    unit_state::{ActiveState, JobResult, JobType, UnitKind, UnrecognisedActiveState},
};
use crate::systemd_link::SystemdLink;

pub type BootChange = boot_change::BootChange<SystemdLink>;
pub type UnitFacts = unit_facts::UnitFacts<SystemdLink>;
pub type Activity = unit_facts::Activity<SystemdLink>;
pub type RootRequest = boot_phase::RootRequest<SystemdLink>;
pub type ManagerVocabulary = manager_vocabulary::ManagerVocabulary<SystemdLink>;
pub type ModuleLoading = manager_vocabulary::ModuleLoading<SystemdLink>;
