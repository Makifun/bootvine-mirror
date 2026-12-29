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

use bootvine_service_manager::boot_timeline::{BootTimeline, JobResultOf, JobTypeOf, UnitNameOf};
pub use bootvine_service_manager::{
    boot_change::{BootChange, JournalExcerpt, JournalLine, LineSeverity},
    boot_phase::{BootProgress, ConsolePrompt, RootRequest, RunRequest, Scope},
    boot_timeline::{
        BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases, BootvineOwnPhase,
        BootvinePhase, BootvinePhaseDrawing, BootvinePhaseStep, BootvinePhaseUnit,
        BootvineRootSwitchMark, BootvineUnwaitedUnits,
    },
    unit_facts::{
        Activity, BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
        BootvineManagerReport, BootvineTrackedUnits, BootvineUnitDrawing, BootvineUnitMilestone,
        BootvineUnitProgress, BootvineUnitRole, JobFailure, RunDeadline, TimeLimit, TransitionTime,
        UnitDescription, UnitFacts, UnitStateReport, UnitTimeouts,
    },
};
use derive_where::derive_where;
use serde::{Deserialize, Serialize};

pub use self::{
    forest_layout::{BootTreeNode, FinishedPhaseTree, RootTargetProgress, UnitSummary},
    unit_status::BootvineUnitStatus,
};
use crate::phases::console_handover::DisplayHandoff;

#[derive_where(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingJob<Timeline: BootTimeline> {
    queued_at: Duration,
    job_type: JobTypeOf<Timeline>,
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
pub struct FailedUnit<Timeline: BootTimeline> {
    pub unit: UnitNameOf<Timeline>,
    pub label: String,
    pub failure: JobFailure,
    pub explanation: FailureExplanation,
}

#[derive_where(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobProgress<Timeline: BootTimeline> {
    NoJob,
    Pending(PendingJob<Timeline>),
    Removed {
        job_type: JobTypeOf<Timeline>,
        result: JobResultOf<Timeline>,
        at: Duration,
    },
}

#[derive_where(Clone, Debug)]
pub(crate) struct UnitRecord<Timeline: BootTimeline> {
    pub(crate) facts: UnitFacts<Timeline::Manager>,
    pub(crate) activity: Activity<Timeline::Manager>,
    pub(crate) progress: JobProgress<Timeline>,
    pub(crate) waits_for: BTreeSet<UnitNameOf<Timeline>>,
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
    ViewerDenied,
}

#[derive(Clone, Debug)]
pub struct FinishedRun {
    pub label: String,
    pub started_at: Duration,
    pub finished_at: Duration,
    pub outcome: RunOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishedPhase<Phase> {
    pub phase: BootvinePhase<Phase>,
    pub finished_units: usize,
    pub failed_units: usize,
    pub started_at: Duration,
    pub reached_at: Duration,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum Root<Timeline: BootTimeline> {
    Unresolved,
    Awaiting(UnitNameOf<Timeline>),
    Queued(UnitNameOf<Timeline>),
}

impl<Timeline: BootTimeline> Root<Timeline> {
    #[must_use]
    pub fn unit(&self) -> Option<&UnitNameOf<Timeline>> {
        match self {
            Self::Unresolved => None,
            Self::Awaiting(unit) | Self::Queued(unit) => Some(unit),
        }
    }
}

#[derive_where(Clone, Debug)]
pub struct BootTracker<Timeline: BootTimeline> {
    pub phase: BootvinePhase<Timeline::Phase>,
    pub origin: Duration,
    pub root: Root<Timeline>,
    pub failed: Vec<FailedUnit<Timeline>>,
    pub finished_phases: Vec<FinishedPhase<Timeline::Phase>>,
    pub finished_phase_trees: Vec<FinishedPhaseTree<Timeline::Phase>>,
    pub finished_runs: Vec<FinishedRun>,
    pub handoff: DisplayHandoff<Timeline>,
    pub run_ending: RunEnding,
    pub shutdown_successor: String,
    pub manager_report: BootvineManagerReport<Timeline::Manager>,
    pub(crate) unit_milestones: Vec<BootvineUnitMilestone<Timeline::Manager>>,
    pub(crate) phase_units: Vec<BootvinePhaseUnit<Timeline>>,
    pub(crate) finished_units_in_earlier_roots: usize,
    pub(crate) finished_units_in_closed_phases: usize,
    pub(crate) failed_units_in_closed_phases: usize,
    pub(crate) shell_units: Vec<UnitNameOf<Timeline>>,
    pub(crate) units: BTreeMap<UnitNameOf<Timeline>, UnitRecord<Timeline>>,
    pub(crate) latest_report: Duration,
}
