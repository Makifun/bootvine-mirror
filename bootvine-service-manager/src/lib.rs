#![forbid(unsafe_code)]
#![deny(unreachable_pub)]

pub mod boot_change;
pub mod boot_phase;
pub mod boot_timeline;
pub mod console_answers;
pub mod console_session_error;
pub mod init_system_install;
pub mod install_error;
mod journal_classification;
pub mod password_request;
pub mod replayed_run;
pub mod service_manager;
pub mod unit_facts;

pub const STARTING_MESSAGE: &str = "starting bootvine";
