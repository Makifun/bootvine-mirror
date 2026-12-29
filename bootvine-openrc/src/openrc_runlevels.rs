use std::{
    convert::Infallible,
    fmt::{self, Display, Formatter},
    str::FromStr,
};

use bootvine_screen::{
    boot_model::{
        BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases, BootvinePhaseDrawing,
        BootvinePhaseStep, BootvineRootSwitchMark, BootvineUnwaitedUnits,
    },
    screen_glyphs::nerd_icons::{SHUTDOWN_ICON, STAGE_TWO_STARTUP_ICON, USER_SESSION_ICON},
};
use bootvine_service_manager::boot_timeline::BootTimeline;
use serde::{Deserialize, Serialize};

use crate::openrc_link::OpenrcLink;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenrcStage {
    Boot,
    Shutdown,
    UserServices,
}

impl Display for OpenrcStage {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Boot => "boot",
            Self::Shutdown => "shutdown",
            Self::UserServices => "user-services",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OpenrcPhase {
    Runlevels,
    Shutdown,
    UserServices,
}

const EVERY_PHASE: [OpenrcPhase; 3] = [
    OpenrcPhase::Runlevels,
    OpenrcPhase::Shutdown,
    OpenrcPhase::UserServices,
];

impl Display for OpenrcPhase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Runlevels => "Runlevels",
            Self::Shutdown => "Shutdown",
            Self::UserServices => "User services",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("OpenRC has no boot phase with this label")]
pub struct UnknownOpenrcPhase;

impl FromStr for OpenrcPhase {
    type Err = UnknownOpenrcPhase;

    fn from_str(label: &str) -> Result<Self, UnknownOpenrcPhase> {
        EVERY_PHASE
            .into_iter()
            .find(|phase| phase.to_string() == label)
            .ok_or(UnknownOpenrcPhase)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OpenrcRunlevels;

impl BootTimeline for OpenrcRunlevels {
    type Manager = OpenrcLink;
    type Phase = OpenrcPhase;

    fn starting_phase(stage: OpenrcStage) -> OpenrcPhase {
        match stage {
            OpenrcStage::Boot => OpenrcPhase::Runlevels,
            OpenrcStage::Shutdown => OpenrcPhase::Shutdown,
            OpenrcStage::UserServices => OpenrcPhase::UserServices,
        }
    }

    fn phase_after(_current: OpenrcPhase, milestone: Infallible) -> BootvinePhaseStep<OpenrcPhase> {
        match milestone {}
    }

    fn phase_drawing(phase: OpenrcPhase) -> BootvinePhaseDrawing {
        match phase {
            OpenrcPhase::Runlevels => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::Expected,
                unwaited_units: BootvineUnwaitedUnits::Drawn,
                boot_end: BootvineBootEnd::Possible,
                earlier_phases: BootvineEarlierPhases::Carried,
                root_switch_mark: BootvineRootSwitchMark::Unmarked,
                nerd_icon: STAGE_TWO_STARTUP_ICON,
            },
            OpenrcPhase::Shutdown => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                unwaited_units: BootvineUnwaitedUnits::Drawn,
                boot_end: BootvineBootEnd::NotYet,
                earlier_phases: BootvineEarlierPhases::Dropped,
                root_switch_mark: BootvineRootSwitchMark::Unmarked,
                nerd_icon: SHUTDOWN_ICON,
            },
            OpenrcPhase::UserServices => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                unwaited_units: BootvineUnwaitedUnits::Hidden,
                boot_end: BootvineBootEnd::Possible,
                earlier_phases: BootvineEarlierPhases::Dropped,
                root_switch_mark: BootvineRootSwitchMark::Unmarked,
                nerd_icon: USER_SESSION_ICON,
            },
        }
    }
}
