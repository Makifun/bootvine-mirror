#![forbid(unsafe_code)]
#![deny(unreachable_pub)]

pub mod boot_change;
pub mod boot_phase;
pub mod console_answers;
pub mod console_session_error;
pub mod init_system_install;
pub mod install_error;
mod journal_classification;
pub mod manager_vocabulary;
pub mod password_request;
pub mod service_manager;
pub mod unit_facts;
pub mod unit_name;

pub const STARTING_MESSAGE: &str = "starting bootvine";
