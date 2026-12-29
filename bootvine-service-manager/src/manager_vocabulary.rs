use crate::unit_name::UnitName;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleLoading {
    ByUnit(UnitName),
    NotTracked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagerVocabulary {
    pub module_loading: ModuleLoading,
    pub handoff_unit: UnitName,
    pub shell_units: Vec<UnitName>,
    pub shutdown_successor: String,
}
