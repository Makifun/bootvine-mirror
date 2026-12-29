use std::{
    fmt::{self, Debug, Display, Formatter},
    str::FromStr,
};

use derive_where::derive_where;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::service_manager::UnitVocabulary;

pub type ManagerOf<Timeline> = <Timeline as BootTimeline>::Manager;
pub type UnitNameOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::UnitName;
pub type UnitStateOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::UnitState;
pub type JobTypeOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::JobType;
pub type JobResultOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::JobResult;
pub type FailureReasonOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::FailureReason;
pub type MilestoneOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::Milestone;
pub type ManagerStageOf<Timeline> = <ManagerOf<Timeline> as UnitVocabulary>::ManagerStage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvinePhaseStep<Phase> {
    Stays,
    Enters(Phase),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineDisplayHandover {
    Expected,
    NotExpected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineUnwaitedUnits {
    Drawn,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineBootEnd {
    Possible,
    NotYet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineEarlierPhases {
    Carried,
    Dropped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineRootSwitchMark {
    Marked,
    Unmarked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootvinePhaseDrawing {
    pub display_handover: BootvineDisplayHandover,
    pub unwaited_units: BootvineUnwaitedUnits,
    pub boot_end: BootvineBootEnd,
    pub earlier_phases: BootvineEarlierPhases,
    pub root_switch_mark: BootvineRootSwitchMark,
    pub nerd_icon: &'static str,
}

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub struct BootvinePhaseUnit<Timeline: BootTimeline> {
    pub unit: UnitNameOf<Timeline>,
    pub enters: Timeline::Phase,
}

pub trait BootTimeline: Sized + 'static {
    type Manager: UnitVocabulary;
    type Phase: Copy + Debug + Eq + Ord + Display + FromStr + Serialize + DeserializeOwned + 'static;

    fn starting_phase(stage: ManagerStageOf<Self>) -> Self::Phase;

    fn phase_after(
        current: Self::Phase,
        milestone: MilestoneOf<Self>,
    ) -> BootvinePhaseStep<Self::Phase>;

    #[must_use]
    fn resumed_phase(starting: Self::Phase, _last_carried: Self::Phase) -> Self::Phase {
        starting
    }

    fn phase_drawing(phase: Self::Phase) -> BootvinePhaseDrawing;

    #[must_use]
    fn phase_units() -> Vec<BootvinePhaseUnit<Self>> {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BootvineOwnPhase {
    ConsoleHandover,
}

impl Display for BootvineOwnPhase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConsoleHandover => formatter.write_str("Hand-over"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BootvinePhase<Phase> {
    OfTimeline(Phase),
    OfBootvine(BootvineOwnPhase),
}

impl<Phase: Display> Display for BootvinePhase<Phase> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::OfTimeline(phase) => Display::fmt(phase, formatter),
            Self::OfBootvine(phase) => Display::fmt(phase, formatter),
        }
    }
}
