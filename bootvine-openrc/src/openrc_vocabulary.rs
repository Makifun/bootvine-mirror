use bootvine_screen::boot_model::Phase;

use crate::phases::system_shutdown::SHUTDOWN_RUNLEVELS;

pub(crate) const PROMPTING_SERVICES: [&str; 1] = ["dmcrypt"];
pub(crate) const BOOT_RUNLEVELS: [&str; 3] = ["sysinit", "boot", "default"];

pub(crate) fn milestone_runlevels(phase: Phase) -> &'static [&'static str] {
    match phase {
        Phase::SystemShutdown => &SHUTDOWN_RUNLEVELS,
        Phase::InitrdModuleLoading
        | Phase::InitrdStartup
        | Phase::RealRootSwitch
        | Phase::StageTwoModuleLoading
        | Phase::StageTwoStartup
        | Phase::ConsoleHandover
        | Phase::UserSessionStartup => &BOOT_RUNLEVELS,
    }
}
