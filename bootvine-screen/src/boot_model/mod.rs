mod boot_change;
pub mod boot_origin;
mod forest_layout;
#[cfg(test)]
mod job_accounting_tests;
mod job_ingestion;
#[cfg(test)]
mod timestamp_order_tests;
mod unit_facts;
mod unit_status;
#[cfg(test)]
mod waiting_forest_tests;
mod waiting_graph;

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use bootvine_service_manager::service_manager::ServiceManager;
pub use bootvine_service_manager::{
    boot_change::{BootChange, JournalExcerpt, JournalLine, LineSeverity},
    boot_phase::{
        BootProgress, ConsolePrompt, Phase, RootRequest, RunRequest, Scope, UnknownPhaseLabel,
    },
    manager_vocabulary::ManagerVocabulary,
    unit_facts::{
        Activity, BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
        BootvineUnitDrawing, BootvineUnitProgress, BootvineUnitRole, JobFailure, RunDeadline,
        TimeLimit, TransitionTime, UnitDescription, UnitFacts, UnitStateReport, UnitTimeouts,
    },
};
use derive_where::derive_where;
use serde::{Deserialize, Serialize};

pub use self::{
    forest_layout::{BootTreeNode, FinishedPhaseTree, RootTargetProgress, UnitSummary},
    unit_status::UnitStatus,
};
use crate::phases::{console_handover::DisplayHandoff, kernel_module_loading::ModuleLoading};

#[derive_where(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingJob<Manager: ServiceManager> {
    pub(crate) id: Manager::JobId,
    queued_at: Duration,
    job_type: Manager::JobType,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureCause {
    pub reason: String,
    pub journal_excerpt: JournalExcerpt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureExplanation {
    Unexplained,
    Reasoned(String),
    Explained(FailureCause),
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub struct FailedUnit<Manager: ServiceManager> {
    pub unit: Manager::UnitName,
    pub label: String,
    pub failure: JobFailure,
    pub explanation: FailureExplanation,
}

#[derive_where(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobProgress<Manager: ServiceManager> {
    NoJob,
    Pending(PendingJob<Manager>),
    Removed {
        job_type: Manager::JobType,
        result: Manager::JobResult,
        at: Duration,
    },
}

#[derive_where(Clone, Debug)]
pub(crate) struct UnitRecord<Manager: ServiceManager> {
    pub(crate) facts: UnitFacts<Manager>,
    pub(crate) activity: Activity<Manager>,
    pub(crate) progress: JobProgress<Manager>,
    pub(crate) waits_for: BTreeSet<Manager::UnitName>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub done: usize,
    pub running: usize,
    pub waiting: usize,
    pub failed: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum JournalLines {
    Awaited,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    Ended,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnding {
    Ongoing,
    BootFinished,
    ManagerExited { at: Duration },
}

#[derive(Clone, Debug)]
pub struct FinishedRun {
    pub label: String,
    pub started_at: Duration,
    pub finished_at: Duration,
    pub outcome: RunOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishedPhase {
    pub phase: Phase,
    pub finished_units: usize,
    pub failed_units: usize,
    pub started_at: Duration,
    pub reached_at: Duration,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum Root<Manager: ServiceManager> {
    Unresolved,
    Awaiting(Manager::UnitName),
    Queued(Manager::UnitName),
}

impl<Manager: ServiceManager> Root<Manager> {
    #[must_use]
    pub fn unit(&self) -> Option<&Manager::UnitName> {
        match self {
            Self::Unresolved => None,
            Self::Awaiting(unit) | Self::Queued(unit) => Some(unit),
        }
    }
}

#[derive_where(Clone, Debug)]
pub struct BootTracker<Manager: ServiceManager> {
    pub phase: Phase,
    pub origin: Duration,
    pub root: Root<Manager>,
    pub failed: Vec<FailedUnit<Manager>>,
    pub finished_phases: Vec<FinishedPhase>,
    pub finished_phase_trees: Vec<FinishedPhaseTree>,
    pub finished_runs: Vec<FinishedRun>,
    pub handoff: DisplayHandoff<Manager>,
    pub run_ending: RunEnding,
    pub shutdown_successor: String,
    pub(crate) module_loading: ModuleLoading<Manager>,
    pub(crate) finished_units_in_earlier_roots: usize,
    pub(crate) finished_units_in_closed_phases: usize,
    pub(crate) failed_units_in_closed_phases: usize,
    pub(crate) shell_units: Vec<Manager::UnitName>,
    pub(crate) units: BTreeMap<Manager::UnitName, UnitRecord<Manager>>,
    pub(crate) latest_report: Duration,
}
