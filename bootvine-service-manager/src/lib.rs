#![forbid(unsafe_code)]
#![deny(unreachable_pub)]

pub mod config_reading;
pub mod console_session_error;
pub mod init_system_install;
pub mod install_error;
pub mod monotonic_clock;
pub mod service_manager;
pub mod system_install;

pub const STARTING_MESSAGE: &str = "starting bootvine";
