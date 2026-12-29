use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
    time::Duration,
};

use bootvine_service_manager::{boot_timeline::BootTimeline, service_manager::UnitVocabulary};
use serde::{Deserialize, Serialize};

use crate::{
    boot_model::{
        Activity, BootTracker, BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases,
        BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
        BootvinePhaseDrawing, BootvinePhaseStep, BootvinePhaseUnit, BootvineRootSwitchMark,
        BootvineTrackedUnits, BootvineUnitDrawing, BootvineUnitMilestone, BootvineUnitProgress,
        BootvineUnitRole, BootvineUnwaitedUnits, TransitionTime, UnitDescription, UnitFacts,
        UnitStateReport, UnitTimeouts,
    },
    screen_glyphs::nerd_icons::{
        INITRD_STARTUP_ICON, MODULE_LOADING_ICON, ROOT_SWITCH_ICON, SERVICE_ICON, SHUTDOWN_ICON,
        STAGE_TWO_STARTUP_ICON, TARGET_ICON, USER_SESSION_ICON,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Phase {
    InitrdModuleLoading,
    InitrdStartup,
    RealRootSwitch,
    StageTwoModuleLoading,
    StageTwoStartup,
    SystemShutdown,
    UserSessionStartup,
}

const EVERY_PHASE: [Phase; 7] = [
    Phase::InitrdModuleLoading,
    Phase::InitrdStartup,
    Phase::RealRootSwitch,
    Phase::StageTwoModuleLoading,
    Phase::StageTwoStartup,
    Phase::SystemShutdown,
    Phase::UserSessionStartup,
];

impl Display for Phase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InitrdModuleLoading => "Initrd: systemd-modules-load",
            Self::InitrdStartup => "Initrd",
            Self::RealRootSwitch => "Root switch",
            Self::StageTwoModuleLoading => "Stage 2: systemd-modules-load",
            Self::StageTwoStartup => "Stage 2",
            Self::SystemShutdown => "Shutdown",
            Self::UserSessionStartup => "User",
        })
    }
}

#[derive(Debug)]
pub(crate) struct UnknownTestPhase;

impl FromStr for Phase {
    type Err = UnknownTestPhase;

    fn from_str(label: &str) -> Result<Self, UnknownTestPhase> {
        EVERY_PHASE
            .into_iter()
            .find(|phase| phase.to_string() == label)
            .ok_or(UnknownTestPhase)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TestMilestone {
    ManagerConnected,
    ModulesLoaded,
    SwitchRootStarted,
}

impl Display for TestMilestone {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

const BOOT_STAGE: BootvinePhaseDrawing = BootvinePhaseDrawing {
    display_handover: BootvineDisplayHandover::Expected,
    unwaited_units: BootvineUnwaitedUnits::Drawn,
    boot_end: BootvineBootEnd::NotYet,
    earlier_phases: BootvineEarlierPhases::Carried,
    root_switch_mark: BootvineRootSwitchMark::Unmarked,
    nerd_icon: INITRD_STARTUP_ICON,
};

pub(crate) struct TestTimeline;

pub(crate) const INITRD_HOOK_UNIT: &str = "initrd-hook.service";

impl BootTimeline for TestTimeline {
    type Manager = TestManager;
    type Phase = Phase;

    fn starting_phase(stage: Phase) -> Phase {
        stage
    }

    fn phase_after(current: Phase, milestone: TestMilestone) -> BootvinePhaseStep<Phase> {
        match (current, milestone) {
            (Phase::InitrdModuleLoading, TestMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(Phase::InitrdStartup)
            }
            (Phase::StageTwoModuleLoading, TestMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(Phase::StageTwoStartup)
            }
            (_, TestMilestone::SwitchRootStarted) => {
                BootvinePhaseStep::Enters(Phase::RealRootSwitch)
            }
            (Phase::RealRootSwitch, TestMilestone::ManagerConnected) => {
                BootvinePhaseStep::Enters(Phase::StageTwoModuleLoading)
            }
            (_, TestMilestone::ModulesLoaded | TestMilestone::ManagerConnected) => {
                BootvinePhaseStep::Stays
            }
        }
    }

    fn resumed_phase(starting: Phase, last_carried: Phase) -> Phase {
        match (starting, last_carried) {
            (Phase::StageTwoModuleLoading, Phase::InitrdStartup) => Phase::RealRootSwitch,
            _ => starting,
        }
    }

    fn phase_units() -> Vec<BootvinePhaseUnit<Self>> {
        vec![BootvinePhaseUnit {
            unit: INITRD_HOOK_UNIT.to_owned(),
            enters: Phase::InitrdStartup,
        }]
    }

    fn phase_drawing(phase: Phase) -> BootvinePhaseDrawing {
        match phase {
            Phase::InitrdModuleLoading => BootvinePhaseDrawing {
                nerd_icon: MODULE_LOADING_ICON,
                ..BOOT_STAGE
            },
            Phase::InitrdStartup => BOOT_STAGE,
            Phase::RealRootSwitch => BootvinePhaseDrawing {
                root_switch_mark: BootvineRootSwitchMark::Marked,
                nerd_icon: ROOT_SWITCH_ICON,
                ..BOOT_STAGE
            },
            Phase::StageTwoModuleLoading => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: MODULE_LOADING_ICON,
                ..BOOT_STAGE
            },
            Phase::StageTwoStartup => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: STAGE_TWO_STARTUP_ICON,
                ..BOOT_STAGE
            },
            Phase::SystemShutdown => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: SHUTDOWN_ICON,
                ..BOOT_STAGE
            },
            Phase::UserSessionStartup => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                unwaited_units: BootvineUnwaitedUnits::Hidden,
                boot_end: BootvineBootEnd::Possible,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: USER_SESSION_ICON,
                ..BOOT_STAGE
            },
        }
    }
}

#[derive(Clone)]
pub(crate) struct TestManager;

impl UnitVocabulary for TestManager {
    type UnitName = String;

    type UnitState = BootvineUnitProgress;

    type JobType = BootvineJobDirection;

    type JobResult = BootvineJobEnding;

    type FailureReason = String;

    type ManagerStage = Phase;

    type Milestone = TestMilestone;

    type ManagerReport = String;

    const SHUTDOWN_SUCCESSOR: &'static str = "systemd-shutdown";

    fn named_unit(written_name: &str) -> String {
        written_name.to_owned()
    }

    fn handoff_unit() -> String {
        String::from(HANDOFF_UNIT)
    }

    fn shell_units() -> Vec<String> {
        ["emergency.service", "rescue.service"]
            .map(String::from)
            .to_vec()
    }

    fn unit_milestones() -> Vec<BootvineUnitMilestone<Self>> {
        vec![BootvineUnitMilestone {
            unit: String::from("systemd-modules-load.service"),
            milestone: TestMilestone::ModulesLoaded,
        }]
    }

    fn tracked_units_after(milestone: TestMilestone) -> BootvineTrackedUnits {
        match milestone {
            TestMilestone::SwitchRootStarted => BootvineTrackedUnits::Forgotten,
            TestMilestone::ManagerConnected | TestMilestone::ModulesLoaded => {
                BootvineTrackedUnits::Kept
            }
        }
    }

    fn unit_label(unit: &String) -> impl Display {
        match unit.rsplit_once('.') {
            Some((prefix, "service" | "device" | "mount")) => prefix.to_owned(),
            Some(_) | None => unit.clone(),
        }
    }

    fn unit_drawing(unit: &String) -> BootvineUnitDrawing {
        match unit.rsplit_once('.') {
            Some((_, "target")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Milestone,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Target",
                    nerd_icon: TARGET_ICON,
                },
            },
            Some((_, "service")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Service",
                    nerd_icon: SERVICE_ICON,
                },
            },
            Some((_, "device" | "mount")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Description,
                kind_tag: BootvineKindTag::Untagged,
            },
            Some(_) | None => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Untagged,
            },
        }
    }

    fn unit_progress(state: BootvineUnitProgress) -> BootvineUnitProgress {
        state
    }

    fn job_direction(job_type: BootvineJobDirection) -> BootvineJobDirection {
        job_type
    }

    fn job_ending(result: BootvineJobEnding) -> BootvineJobEnding {
        result
    }
}

pub(crate) struct QueuedUnit {
    pub facts: UnitFacts<TestManager>,
    pub waits_for: Vec<String>,
    pub activity: Activity<TestManager>,
    pub kind: BootvineJobDirection,
}

pub(crate) fn facts(name: &str) -> UnitFacts<TestManager> {
    UnitFacts {
        name: name.to_owned(),
        description: UnitDescription::Missing,
        timeouts: UnitTimeouts::default(),
    }
}

pub(crate) fn activating(since: Duration) -> Activity<TestManager> {
    Activity {
        state: UnitStateReport::Reported(BootvineUnitProgress::Starting),
        inactive_exit: TransitionTime::At(since),
        ..Activity::default()
    }
}

pub(crate) fn waiting(name: &str, after: &[&str]) -> QueuedUnit {
    QueuedUnit {
        facts: facts(name),
        waits_for: after.iter().copied().map(String::from).collect(),
        activity: Activity::default(),
        kind: BootvineJobDirection::Start,
    }
}

pub(crate) fn running(name: &str, after: &[&str], since: Duration) -> QueuedUnit {
    QueuedUnit {
        activity: activating(since),
        ..waiting(name, after)
    }
}

pub(crate) const HANDOFF_UNIT: &str = "display-manager.service";

pub(crate) fn queued_boot(
    phase: Phase,
    queued_at: Duration,
    units: impl IntoIterator<Item = QueuedUnit>,
) -> BootTracker<TestTimeline> {
    let mut state = BootTracker::new(phase);
    let mut queued_units = units.into_iter();
    if let Some(root_unit) = queued_units.next() {
        state.set_root(root_unit.facts.name.clone());
        queue_unit(&mut state, root_unit, queued_at);
    }
    queued_units.for_each(|unit| queue_unit(&mut state, unit, queued_at));
    state
}

pub(crate) fn queue_unit(
    state: &mut BootTracker<TestTimeline>,
    unit: QueuedUnit,
    queued_at: Duration,
) {
    let name = unit.facts.name.clone();
    state.track_unit(unit.facts, unit.activity);
    state.queue_job(&name, unit.kind, queued_at);
    state.order_job(&name, unit.waits_for);
}
