use derive_where::derive_where;

use crate::service_manager::UnitVocabulary;

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum ModuleLoading<Manager: UnitVocabulary> {
    ByUnit(Manager::UnitName),
    NotTracked,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub struct ManagerVocabulary<Manager: UnitVocabulary> {
    pub module_loading: ModuleLoading<Manager>,
    pub handoff_unit: Manager::UnitName,
    pub shell_units: Vec<Manager::UnitName>,
    pub shutdown_successor: String,
}
