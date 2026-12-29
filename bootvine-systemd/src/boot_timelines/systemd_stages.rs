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
pub enum SystemdPhase {
    InitrdModulesLoad,
    Initrd,
    SwitchRoot,
    UserspaceModulesLoad,
    Userspace,
    Shutdown,
    UserManager,
}

const EVERY_PHASE: [SystemdPhase; 7] = [
    SystemdPhase::InitrdModulesLoad,
    SystemdPhase::Initrd,
    SystemdPhase::SwitchRoot,
    SystemdPhase::UserspaceModulesLoad,
    SystemdPhase::Userspace,
    SystemdPhase::Shutdown,
    SystemdPhase::UserManager,
];

impl Display for SystemdPhase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InitrdModulesLoad => "Initrd: systemd-modules-load",
            Self::Initrd => "Initrd",
            Self::SwitchRoot => "Switch root",
            Self::UserspaceModulesLoad => "Userspace: systemd-modules-load",
            Self::Userspace => "Userspace",
            Self::Shutdown => "Shutdown",
            Self::UserManager => "User manager",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("systemd has no boot stage with this label")]
pub struct UnknownSystemdPhase;

impl FromStr for SystemdPhase {
    type Err = UnknownSystemdPhase;

    fn from_str(label: &str) -> Result<Self, UnknownSystemdPhase> {
        EVERY_PHASE
            .into_iter()
            .find(|phase| phase.to_string() == label)
            .ok_or(UnknownSystemdPhase)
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
pub struct SystemdStages;

impl BootTimeline for SystemdStages {
    type Manager = SystemdLink;
    type Phase = SystemdPhase;

    fn starting_phase(stage: SystemdManagerStage) -> SystemdPhase {
        match stage {
            SystemdManagerStage::Initrd => SystemdPhase::InitrdModulesLoad,
            SystemdManagerStage::Userspace => SystemdPhase::UserspaceModulesLoad,
            SystemdManagerStage::Shutdown => SystemdPhase::Shutdown,
            SystemdManagerStage::UserManager => SystemdPhase::UserManager,
        }
    }

    fn phase_after(
        current: SystemdPhase,
        milestone: SystemdMilestone,
    ) -> BootvinePhaseStep<SystemdPhase> {
        match (current, milestone) {
            (SystemdPhase::InitrdModulesLoad, SystemdMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(SystemdPhase::Initrd)
            }
            (SystemdPhase::UserspaceModulesLoad, SystemdMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(SystemdPhase::Userspace)
            }
            (_, SystemdMilestone::SwitchRootStarted) => {
                BootvinePhaseStep::Enters(SystemdPhase::SwitchRoot)
            }
            (SystemdPhase::SwitchRoot, SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Enters(SystemdPhase::UserspaceModulesLoad)
            }
            (_, SystemdMilestone::ModulesLoaded | SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Stays
            }
        }
    }

    fn resumed_phase(starting: SystemdPhase, last_carried: SystemdPhase) -> SystemdPhase {
        match (starting, last_carried) {
            (SystemdPhase::UserspaceModulesLoad, SystemdPhase::Initrd) => SystemdPhase::SwitchRoot,
            _ => starting,
        }
    }

    fn phase_drawing(phase: SystemdPhase) -> BootvinePhaseDrawing {
        match phase {
            SystemdPhase::InitrdModulesLoad => BootvinePhaseDrawing {
                nerd_icon: MODULE_LOADING_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            SystemdPhase::Initrd => SYSTEM_BOOT_STAGE,
            SystemdPhase::SwitchRoot => BootvinePhaseDrawing {
                root_switch_mark: BootvineRootSwitchMark::Marked,
                nerd_icon: ROOT_SWITCH_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            SystemdPhase::UserspaceModulesLoad => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: MODULE_LOADING_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            SystemdPhase::Userspace => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: STAGE_TWO_STARTUP_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            SystemdPhase::Shutdown => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: SHUTDOWN_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            SystemdPhase::UserManager => BootvinePhaseDrawing {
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

#[cfg(test)]
mod tests {
    use bootvine_screen::boot_model::BootvinePhaseStep;
    use bootvine_service_manager::boot_timeline::BootTimeline;

    use super::{SystemdPhase, SystemdStages, UnknownSystemdPhase};
    use crate::systemd_terms::{SystemdManagerStage, SystemdMilestone};

    #[test]
    fn a_boot_from_the_initrd_passes_through_the_stages_systemd_names() {
        let milestones = [
            SystemdMilestone::ModulesLoaded,
            SystemdMilestone::SwitchRootStarted,
            SystemdMilestone::ManagerConnected,
            SystemdMilestone::ModulesLoaded,
        ];
        let entered: Vec<_> = milestones
            .into_iter()
            .scan(
                SystemdStages::starting_phase(SystemdManagerStage::Initrd),
                |current, milestone| {
                    if let BootvinePhaseStep::Enters(entered) =
                        SystemdStages::phase_after(*current, milestone)
                    {
                        *current = entered;
                    }
                    Some(current.to_string())
                },
            )
            .collect();
        assert_eq!(
            entered,
            [
                "Initrd",
                "Switch root",
                "Userspace: systemd-modules-load",
                "Userspace"
            ]
        );
    }

    #[test]
    fn a_phase_label_of_the_nixos_timeline_is_not_a_systemd_stage() {
        assert_eq!("Stage 2".parse::<SystemdPhase>(), Err(UnknownSystemdPhase));
        assert_eq!("Userspace".parse(), Ok(SystemdPhase::Userspace));
    }
}
