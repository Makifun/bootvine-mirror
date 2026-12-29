use derive_where::derive_where;

use crate::service_manager::UnitVocabulary;

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum RootRequest<Manager: UnitVocabulary> {
    Named(Manager::UnitName),
    ManagerDefault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    System,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunRequest {
    Boot,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootProgress {
    InProgress,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsolePrompt {
    Showing,
    Absent,
}
