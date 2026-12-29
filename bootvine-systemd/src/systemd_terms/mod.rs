mod boot_milestone;
mod job_id;
mod manager_instance;
mod manager_report;
mod unit_name;
mod unit_state;

use bootvine_service_manager::{boot_change, boot_phase, unit_facts};

pub use self::{
    boot_milestone::{SystemdManagerStage, SystemdMilestone, UnrecognisedManagerStage},
    job_id::JobId,
    manager_instance::{BootvineUnitKey, ManagerInstance, UserId},
    manager_report::{SystemState, SystemdManagerReport},
    unit_name::UnitName,
    unit_state::{ActiveState, JobResult, JobType, UnitKind, UnrecognisedActiveState},
};
use crate::systemd_link::SystemdLink;

pub type BootChange = boot_change::BootChange<SystemdLink>;
pub type UnitFacts = unit_facts::UnitFacts<SystemdLink>;
pub type Activity = unit_facts::Activity<SystemdLink>;
pub type RootRequest = boot_phase::RootRequest<SystemdLink>;
pub type BootvineUnitMilestone = unit_facts::BootvineUnitMilestone<SystemdLink>;
