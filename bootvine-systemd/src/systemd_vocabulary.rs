use bootvine_screen::{
    boot_model::{ManagerVocabulary, UnitName},
    phases::kernel_module_loading::ModuleLoading,
};

use crate::phases::{
    console_handover::HANDOFF_UNIT, kernel_module_loading::MODULE_LOADING_UNIT,
    maintenance_shell::SHELL_UNITS, system_shutdown::SHUTDOWN_SUCCESSOR,
};

#[must_use]
pub fn systemd_vocabulary() -> ManagerVocabulary {
    ManagerVocabulary {
        module_loading: ModuleLoading::ByUnit(UnitName::from(MODULE_LOADING_UNIT)),
        handoff_unit: UnitName::from(HANDOFF_UNIT),
        shell_units: SHELL_UNITS.map(UnitName::from).to_vec(),
        shutdown_successor: SHUTDOWN_SUCCESSOR.to_owned(),
    }
}
