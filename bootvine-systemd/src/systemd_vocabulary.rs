use crate::{
    phases::{
        console_handover::HANDOFF_UNIT, kernel_module_loading::MODULE_LOADING_UNIT,
        maintenance_shell::SHELL_UNITS, system_shutdown::SHUTDOWN_SUCCESSOR,
    },
    systemd_terms::{ManagerInstance, ManagerVocabulary, ModuleLoading},
};

#[must_use]
pub fn systemd_vocabulary() -> ManagerVocabulary {
    ManagerVocabulary {
        module_loading: ModuleLoading::ByUnit(
            ManagerInstance::System.unit_named(MODULE_LOADING_UNIT),
        ),
        handoff_unit: ManagerInstance::System.unit_named(HANDOFF_UNIT),
        shell_units: SHELL_UNITS
            .map(|shell_unit| ManagerInstance::System.unit_named(shell_unit))
            .to_vec(),
        shutdown_successor: SHUTDOWN_SUCCESSOR.to_owned(),
    }
}
