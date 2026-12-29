use std::time::Duration;

use crate::{
    unit_facts::{Activity, JobResult, JobType, UnitFacts},
    unit_name::UnitName,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureCause {
    pub reason: String,
    pub journal_excerpt: JournalExcerpt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalExcerpt {
    Lines(Vec<JournalLine>),
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalLine {
    pub severity: LineSeverity,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSeverity {
    Error,
    Warning,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootChange {
    TrackUnit {
        facts: UnitFacts,
        activity: Activity,
    },
    UpdateActivity {
        unit: UnitName,
        activity: Activity,
    },
    QueueJob {
        id: u32,
        unit: UnitName,
        kind: JobType,
        at: Duration,
    },
    FinishJob {
        id: u32,
        result: JobResult,
        at: Duration,
    },
    ReasonFailure {
        unit: UnitName,
        reason: String,
    },
    ExplainFailure {
        unit: UnitName,
        cause: FailureCause,
    },
    SetRoot(UnitName),
    SetHandoff(UnitName),
    SetOrigin(Duration),
    SwitchRoot {
        at: Duration,
    },
    ManagerConnected {
        at: Duration,
    },
    ForgetJobs,
    ManagerExited {
        at: Duration,
    },
    BootFinished,
}
