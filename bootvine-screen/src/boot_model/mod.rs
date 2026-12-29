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

use std::{collections::HashMap, time::Duration};

pub use bootvine_service_manager::{
    boot_change::{BootChange, FailureCause, JournalExcerpt, JournalLine, LineSeverity},
    boot_phase::{
        BootProgress, ConsolePrompt, Phase, RootRequest, RunRequest, Scope, UnknownPhaseLabel,
    },
    manager_vocabulary::ManagerVocabulary,
    unit_facts::{
        ActiveState, Activity, JobResult, JobType, RunDeadline, TimeLimit, TransitionTime,
        UnitDescription, UnitFacts, UnitKind, UnitTimeouts,
    },
    unit_name::UnitName,
};
use serde::{Deserialize, Serialize};

pub use self::{
    forest_layout::{BootTreeNode, FinishedPhaseTree, RootTargetProgress, UnitSummary},
    unit_status::UnitStatus,
};
use crate::phases::{console_handover::DisplayHandoff, kernel_module_loading::ModuleLoading};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingJob {
    id: u32,
    queued_at: Duration,
    job_type: JobType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobFailure {
    Failed,
    Timeout,
    Dependency,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureExplanation {
    Unexplained,
    Reasoned(String),
    Explained(FailureCause),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedUnit {
    pub unit: UnitName,
    pub label: String,
    pub failure: JobFailure,
    pub explanation: FailureExplanation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobProgress {
    NoJob,
    Pending(PendingJob),
    Removed {
        job_type: JobType,
        result: JobResult,
        at: Duration,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct UnitRecord {
    pub(crate) facts: UnitFacts,
    pub(crate) activity: Activity,
    pub(crate) progress: JobProgress,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Root {
    Unresolved,
    Awaiting(UnitName),
    Queued(UnitName),
}

impl Root {
    #[must_use]
    pub fn unit(&self) -> Option<&UnitName> {
        match self {
            Self::Unresolved => None,
            Self::Awaiting(unit) | Self::Queued(unit) => Some(unit),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BootTracker {
    pub phase: Phase,
    pub origin: Duration,
    pub root: Root,
    pub failed: Vec<FailedUnit>,
    pub finished_phases: Vec<FinishedPhase>,
    pub finished_phase_trees: Vec<FinishedPhaseTree>,
    pub finished_runs: Vec<FinishedRun>,
    pub handoff: DisplayHandoff,
    pub run_ending: RunEnding,
    pub shutdown_successor: String,
    pub(crate) module_loading: ModuleLoading,
    pub(crate) finished_units_in_earlier_roots: usize,
    pub(crate) finished_units_in_closed_phases: usize,
    pub(crate) failed_units_in_closed_phases: usize,
    pub(crate) shell_units: Vec<UnitName>,
    pub(crate) units: HashMap<UnitName, UnitRecord>,
    pub(crate) jobs: HashMap<u32, UnitName>,
    pub(crate) latest_report: Duration,
}
