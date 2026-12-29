#![deny(unreachable_pub)]

mod boot_feed;
pub mod boot_timelines;
mod bootvine_runs;
mod descriptor_streams;
mod failure_reason;
mod journal_tail;
mod link_error;
mod monotonic_clock;
mod password_agent;
mod phases;
mod private_socket;
mod replayed_boot;
mod stable_descriptor_registration;
mod status_output;
mod systemd_bus;
mod systemd_install;
mod systemd_link;
pub mod systemd_terms;
mod unit_properties;
mod user_manager_feed;

pub use crate::{
    bootvine_runs::{BootvineRun, LoggedVersion, RunRecordError, this_boot_bootvine_runs},
    failure_reason::{FailureReason, MainStatus, ServiceFailure, ServiceResult},
    journal_tail::{JournalFieldError, JournalReadError},
    link_error::LinkError,
    replayed_boot::{ReplayError, replayed_run},
    systemd_install::{SystemdHealthFinding, SystemdInstallError, health_findings},
    systemd_link::SystemdLink,
};
