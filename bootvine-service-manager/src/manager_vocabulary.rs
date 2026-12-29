use derive_where::derive_where;

use crate::service_manager::UnitVocabulary;

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum ModuleLoading<Manager: UnitVocabulary> {
    ByUnit(Manager::UnitName),
    NotTracked,
}
