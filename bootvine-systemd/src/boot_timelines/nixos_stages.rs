use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
};

use bootvine_screen::{
    boot_model::{
        BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases, BootvinePhaseDrawing,
        BootvinePhaseStep, BootvineRootSwitchMark, BootvineUnwaitedUnits,
    },
    screen_glyphs::nerd_icons::{
        INITRD_STARTUP_ICON, MODULE_LOADING_ICON, ROOT_SWITCH_ICON, SHUTDOWN_ICON,
        STAGE_TWO_STARTUP_ICON, USER_SESSION_ICON,
    },
};
use bootvine_service_manager::boot_timeline::BootTimeline;
use serde::{Deserialize, Serialize};

use crate::{
    systemd_link::SystemdLink,
    systemd_terms::{SystemdManagerStage, SystemdMilestone},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NixosPhase {
    InitrdModuleLoading,
    InitrdStartup,
    RealRootSwitch,
    StageTwoModuleLoading,
    StageTwoStartup,
    SystemShutdown,
    UserSessionStartup,
}

const EVERY_PHASE: [NixosPhase; 7] = [
    NixosPhase::InitrdModuleLoading,
    NixosPhase::InitrdStartup,
    NixosPhase::RealRootSwitch,
    NixosPhase::StageTwoModuleLoading,
    NixosPhase::StageTwoStartup,
    NixosPhase::SystemShutdown,
    NixosPhase::UserSessionStartup,
];

impl Display for NixosPhase {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("NixOS has no boot phase with this label")]
pub struct UnknownNixosPhase;

impl FromStr for NixosPhase {
    type Err = UnknownNixosPhase;

    fn from_str(label: &str) -> Result<Self, UnknownNixosPhase> {
        EVERY_PHASE
            .into_iter()
            .find(|phase| phase.to_string() == label)
            .ok_or(UnknownNixosPhase)
    }
}

const SYSTEM_BOOT_STAGE: BootvinePhaseDrawing = BootvinePhaseDrawing {
    display_handover: BootvineDisplayHandover::Expected,
    unwaited_units: BootvineUnwaitedUnits::Drawn,
    boot_end: BootvineBootEnd::NotYet,
    earlier_phases: BootvineEarlierPhases::Carried,
    root_switch_mark: BootvineRootSwitchMark::Unmarked,
    nerd_icon: INITRD_STARTUP_ICON,
};

#[derive(Clone, Copy, Debug)]
pub struct NixosStages;

impl BootTimeline for NixosStages {
    type Manager = SystemdLink;
    type Phase = NixosPhase;

    fn starting_phase(stage: SystemdManagerStage) -> NixosPhase {
        match stage {
            SystemdManagerStage::Initrd => NixosPhase::InitrdModuleLoading,
            SystemdManagerStage::Userspace => NixosPhase::StageTwoModuleLoading,
            SystemdManagerStage::Shutdown => NixosPhase::SystemShutdown,
            SystemdManagerStage::UserManager => NixosPhase::UserSessionStartup,
        }
    }

    fn phase_after(
        current: NixosPhase,
        milestone: SystemdMilestone,
    ) -> BootvinePhaseStep<NixosPhase> {
        match (current, milestone) {
            (NixosPhase::InitrdModuleLoading, SystemdMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(NixosPhase::InitrdStartup)
            }
            (NixosPhase::StageTwoModuleLoading, SystemdMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(NixosPhase::StageTwoStartup)
            }
            (_, SystemdMilestone::SwitchRootStarted) => {
                BootvinePhaseStep::Enters(NixosPhase::RealRootSwitch)
            }
            (NixosPhase::RealRootSwitch, SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Enters(NixosPhase::StageTwoModuleLoading)
            }
            (_, SystemdMilestone::ModulesLoaded | SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Stays
            }
        }
    }

    fn resumed_phase(starting: NixosPhase, last_carried: NixosPhase) -> NixosPhase {
        match (starting, last_carried) {
            (NixosPhase::StageTwoModuleLoading, NixosPhase::InitrdStartup) => {
                NixosPhase::RealRootSwitch
            }
            _ => starting,
        }
    }

    fn phase_drawing(phase: NixosPhase) -> BootvinePhaseDrawing {
        match phase {
            NixosPhase::InitrdModuleLoading => BootvinePhaseDrawing {
                nerd_icon: MODULE_LOADING_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            NixosPhase::InitrdStartup => SYSTEM_BOOT_STAGE,
            NixosPhase::RealRootSwitch => BootvinePhaseDrawing {
                root_switch_mark: BootvineRootSwitchMark::Marked,
                nerd_icon: ROOT_SWITCH_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            NixosPhase::StageTwoModuleLoading => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: MODULE_LOADING_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            NixosPhase::StageTwoStartup => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: STAGE_TWO_STARTUP_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            NixosPhase::SystemShutdown => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: SHUTDOWN_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            NixosPhase::UserSessionStartup => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                unwaited_units: BootvineUnwaitedUnits::Hidden,
                boot_end: BootvineBootEnd::Possible,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: USER_SESSION_ICON,
                ..SYSTEM_BOOT_STAGE
            },
        }
    }
}
