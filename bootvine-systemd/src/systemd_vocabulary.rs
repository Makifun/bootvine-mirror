use bootvine_screen::{
    boot_model::ManagerVocabulary, phases::kernel_module_loading::ModuleLoading,
};

use crate::phases::{
    console_handover::HANDOFF_UNIT, kernel_module_loading::MODULE_LOADING_UNIT,
    maintenance_shell::SHELL_UNITS, system_shutdown::SHUTDOWN_SUCCESSOR,
};

#[must_use]
pub fn systemd_vocabulary() -> ManagerVocabulary {
    ManagerVocabulary {
        module_loading: ModuleLoading::ByUnit(MODULE_LOADING_UNIT.to_owned()),
        handoff_unit: HANDOFF_UNIT.to_owned(),
        shell_units: SHELL_UNITS.map(str::to_owned).to_vec(),
        shutdown_successor: SHUTDOWN_SUCCESSOR.to_owned(),
    }
}
