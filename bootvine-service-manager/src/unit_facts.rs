use std::{
    fmt::{self, Display, Formatter},
    time::Duration,
};

use derive_where::derive_where;

use crate::service_manager::UnitVocabulary;

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum BootvineManagerReport<Manager: UnitVocabulary> {
    Reported(Manager::ManagerReport),
    Unreported,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeLimit {
    Within(Duration),
    #[default]
    Unlimited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RunDeadline {
    At(Duration),
    Unlimited,
}

impl TimeLimit {
    #[must_use]
    pub fn deadline_from(self, started_at: Duration) -> RunDeadline {
        match self {
            Self::Within(limit) => RunDeadline::At(started_at + limit),
            Self::Unlimited => RunDeadline::Unlimited,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionTime {
    At(Duration),
    #[default]
    Unreported,
}

impl TransitionTime {
    #[must_use]
    pub fn or(self, earlier_report: Self) -> Self {
        match self {
            Self::At(_) => self,
            Self::Unreported => earlier_report,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UnitDescription {
    Text(String),
    #[default]
    Missing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitTimeouts {
    pub start: TimeLimit,
    pub stop: TimeLimit,
    pub job: TimeLimit,
    pub job_running: TimeLimit,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub struct UnitFacts<Manager: UnitVocabulary> {
    pub name: Manager::UnitName,
    pub description: UnitDescription,
    pub timeouts: UnitTimeouts,
}

#[derive_where(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnitStateReport<Manager: UnitVocabulary> {
    Reported(Manager::UnitState),
    #[derive_where(default)]
    Unreported,
}

impl<Manager: UnitVocabulary> UnitStateReport<Manager> {
    #[must_use]
    pub fn or(self, earlier_report: Self) -> Self {
        match self {
            Self::Reported(_) => self,
            Self::Unreported => earlier_report,
        }
    }

    #[must_use]
    pub fn progress(self) -> BootvineUnitProgress {
        match self {
            Self::Reported(state) => Manager::unit_progress(state),
            Self::Unreported => BootvineUnitProgress::NotStarted,
        }
    }
}

#[derive_where(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity<Manager: UnitVocabulary> {
    pub state: UnitStateReport<Manager>,
    pub inactive_exit: TransitionTime,
    pub active_enter: TransitionTime,
    pub active_exit: TransitionTime,
}

impl<Manager: UnitVocabulary> Activity<Manager> {
    pub fn reported_times(self) -> impl Iterator<Item = Duration> {
        [self.inactive_exit, self.active_enter, self.active_exit]
            .into_iter()
            .filter_map(|transition| match transition {
                TransitionTime::At(at) => Some(at),
                TransitionTime::Unreported => None,
            })
    }

    #[must_use]
    pub fn merge(self, newer: Self) -> Self {
        Self {
            state: newer.state.or(self.state),
            inactive_exit: newer.inactive_exit.or(self.inactive_exit),
            active_enter: newer.active_enter.or(self.active_enter),
            active_exit: newer.active_exit.or(self.active_exit),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineUnitProgress {
    NotStarted,
    Starting,
    Started,
    Changing,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineJobDirection {
    Start,
    Stop,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobFailure {
    Failed,
    Timeout,
    Dependency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineJobEnding {
    Done,
    Dropped,
    Failed(JobFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineUnitRole {
    Milestone,
    Work,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineLabelSource {
    Name,
    Description,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootvineUnitDrawing {
    pub role: BootvineUnitRole,
    pub label_source: BootvineLabelSource,
    pub kind_tag: BootvineKindTag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineKindTag {
    Tagged {
        word: &'static str,
        nerd_icon: &'static str,
    },
    Untagged,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub struct BootvineUnitMilestone<Manager: UnitVocabulary> {
    pub unit: Manager::UnitName,
    pub milestone: Manager::Milestone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineTrackedUnits {
    Kept,
    Forgotten,
}

impl Display for BootvineUnitProgress {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotStarted => "not started",
            Self::Starting => "starting",
            Self::Started => "started",
            Self::Changing => "changing",
            Self::Failed => "failed",
        })
    }
}

impl Display for BootvineJobDirection {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Unknown => "unknown",
        })
    }
}

impl Display for BootvineJobEnding {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Done => "done",
            Self::Dropped => "dropped",
            Self::Failed(_) => "failed",
        })
    }
}
