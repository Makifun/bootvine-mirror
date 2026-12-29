use bootvine_screen::{
    boot_model::{ManagerVocabulary, Phase, UnitName},
    phases::kernel_module_loading::ModuleLoading,
};

use crate::phases::{
    console_handover::HANDOFF_SERVICE,
    system_shutdown::{SHUTDOWN_RUNLEVELS, SHUTDOWN_SUCCESSOR},
};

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

#[must_use]
pub fn openrc_vocabulary() -> ManagerVocabulary {
    ManagerVocabulary {
        module_loading: ModuleLoading::NotTracked,
        handoff_unit: UnitName::from(HANDOFF_SERVICE),
        shell_units: Vec::new(),
        shutdown_successor: SHUTDOWN_SUCCESSOR.to_owned(),
    }
}
