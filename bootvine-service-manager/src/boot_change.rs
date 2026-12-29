use std::time::Duration;

use derive_where::derive_where;

use crate::{
    service_manager::ServiceManager,
    unit_facts::{Activity, UnitFacts},
};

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

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum BootChange<Manager: ServiceManager> {
    TrackUnit {
        facts: UnitFacts<Manager>,
        activity: Activity<Manager>,
    },
    UpdateActivity {
        unit: Manager::UnitName,
        activity: Activity<Manager>,
    },
    QueueJob {
        id: Manager::JobId,
        unit: Manager::UnitName,
        kind: Manager::JobType,
        at: Duration,
    },
    OrderJob {
        waiter: Manager::UnitName,
        waits_for: Vec<Manager::UnitName>,
    },
    FinishJob {
        unit: Manager::UnitName,
        id: Manager::JobId,
        result: Manager::JobResult,
        at: Duration,
    },
    ReasonFailure {
        unit: Manager::UnitName,
        reason: Manager::FailureReason,
    },
    ExplainFailure {
        unit: Manager::UnitName,
        reason: Manager::FailureReason,
        journal_excerpt: JournalExcerpt,
    },
    SetRoot(Manager::UnitName),
    SetHandoff(Manager::UnitName),
    SetOrigin(Duration),
    SwitchRoot {
        at: Duration,
    },
    ManagerConnected {
        at: Duration,
    },
    ForgetJobs(Vec<Manager::UnitName>),
    ManagerExited {
        at: Duration,
    },
    BootFinished,
}
