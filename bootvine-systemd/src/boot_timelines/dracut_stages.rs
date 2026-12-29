use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
};

use bootvine_screen::{
    boot_model::{
        BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases, BootvinePhaseDrawing,
        BootvinePhaseStep, BootvinePhaseUnit, BootvineRootSwitchMark, BootvineUnwaitedUnits,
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
    systemd_terms::{ManagerInstance, SystemdManagerStage, SystemdMilestone},
};

const PRE_UDEV_HOOK_UNIT: &str = "dracut-pre-udev.service";
const INITQUEUE_HOOK_UNIT: &str = "dracut-initqueue.service";
const MOUNT_HOOK_UNIT: &str = "dracut-mount.service";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DracutPhase {
    InitrdPreUdev,
    InitrdInitqueue,
    InitrdMount,
    InitrdPrePivot,
    SwitchRoot,
    UserspaceModulesLoad,
    Userspace,
    Shutdown,
    UserManager,
}

const EVERY_PHASE: [DracutPhase; 9] = [
    DracutPhase::InitrdPreUdev,
    DracutPhase::InitrdInitqueue,
    DracutPhase::InitrdMount,
    DracutPhase::InitrdPrePivot,
    DracutPhase::SwitchRoot,
    DracutPhase::UserspaceModulesLoad,
    DracutPhase::Userspace,
    DracutPhase::Shutdown,
    DracutPhase::UserManager,
];

impl Display for DracutPhase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InitrdPreUdev => "Initrd: dracut pre-udev",
            Self::InitrdInitqueue => "Initrd: dracut initqueue",
            Self::InitrdMount => "Initrd: dracut mount",
            Self::InitrdPrePivot => "Initrd: dracut pre-pivot",
            Self::SwitchRoot => "Switch root",
            Self::UserspaceModulesLoad => "Userspace: systemd-modules-load",
            Self::Userspace => "Userspace",
            Self::Shutdown => "Shutdown",
            Self::UserManager => "User manager",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a dracut boot has no phase with this label")]
pub struct UnknownDracutPhase;

impl FromStr for DracutPhase {
    type Err = UnknownDracutPhase;

    fn from_str(label: &str) -> Result<Self, UnknownDracutPhase> {
        EVERY_PHASE
            .into_iter()
            .find(|phase| phase.to_string() == label)
            .ok_or(UnknownDracutPhase)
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
pub struct DracutStages;

impl BootTimeline for DracutStages {
    type Manager = SystemdLink;
    type Phase = DracutPhase;

    fn starting_phase(stage: SystemdManagerStage) -> DracutPhase {
        match stage {
            SystemdManagerStage::Initrd => DracutPhase::InitrdPreUdev,
            SystemdManagerStage::Userspace => DracutPhase::UserspaceModulesLoad,
            SystemdManagerStage::Shutdown => DracutPhase::Shutdown,
            SystemdManagerStage::UserManager => DracutPhase::UserManager,
        }
    }

    fn phase_after(
        current: DracutPhase,
        milestone: SystemdMilestone,
    ) -> BootvinePhaseStep<DracutPhase> {
        match (current, milestone) {
            (DracutPhase::UserspaceModulesLoad, SystemdMilestone::ModulesLoaded) => {
                BootvinePhaseStep::Enters(DracutPhase::Userspace)
            }
            (_, SystemdMilestone::SwitchRootStarted) => {
                BootvinePhaseStep::Enters(DracutPhase::SwitchRoot)
            }
            (DracutPhase::SwitchRoot, SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Enters(DracutPhase::UserspaceModulesLoad)
            }
            (_, SystemdMilestone::ModulesLoaded | SystemdMilestone::ManagerConnected) => {
                BootvinePhaseStep::Stays
            }
        }
    }

    fn resumed_phase(starting: DracutPhase, last_carried: DracutPhase) -> DracutPhase {
        match (starting, last_carried) {
            (
                DracutPhase::UserspaceModulesLoad,
                DracutPhase::InitrdPreUdev
                | DracutPhase::InitrdInitqueue
                | DracutPhase::InitrdMount
                | DracutPhase::InitrdPrePivot,
            ) => DracutPhase::SwitchRoot,
            _ => starting,
        }
    }

    fn phase_units() -> Vec<BootvinePhaseUnit<Self>> {
        [
            (PRE_UDEV_HOOK_UNIT, DracutPhase::InitrdInitqueue),
            (INITQUEUE_HOOK_UNIT, DracutPhase::InitrdMount),
            (MOUNT_HOOK_UNIT, DracutPhase::InitrdPrePivot),
        ]
        .into_iter()
        .map(|(hook_unit, enters)| BootvinePhaseUnit {
            unit: ManagerInstance::System.unit_named(hook_unit),
            enters,
        })
        .collect()
    }

    fn phase_drawing(phase: DracutPhase) -> BootvinePhaseDrawing {
        match phase {
            DracutPhase::InitrdPreUdev
            | DracutPhase::InitrdInitqueue
            | DracutPhase::InitrdMount
            | DracutPhase::InitrdPrePivot => SYSTEM_BOOT_STAGE,
            DracutPhase::SwitchRoot => BootvinePhaseDrawing {
                root_switch_mark: BootvineRootSwitchMark::Marked,
                nerd_icon: ROOT_SWITCH_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            DracutPhase::UserspaceModulesLoad => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: MODULE_LOADING_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            DracutPhase::Userspace => BootvinePhaseDrawing {
                boot_end: BootvineBootEnd::Possible,
                nerd_icon: STAGE_TWO_STARTUP_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            DracutPhase::Shutdown => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::NotExpected,
                earlier_phases: BootvineEarlierPhases::Dropped,
                nerd_icon: SHUTDOWN_ICON,
                ..SYSTEM_BOOT_STAGE
            },
            DracutPhase::UserManager => BootvinePhaseDrawing {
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

    use super::{DracutPhase, DracutStages, UnknownDracutPhase};
    use crate::systemd_terms::{SystemdManagerStage, SystemdMilestone};

    #[test]
    fn the_hook_units_enter_the_initrd_phases_in_the_order_dracut_runs_them() {
        let entered: Vec<_> = DracutStages::phase_units()
            .into_iter()
            .map(|phase_unit| format!("{} -> {}", phase_unit.unit.name, phase_unit.enters))
            .collect();
        assert_eq!(
            entered,
            [
                "dracut-pre-udev.service -> Initrd: dracut initqueue",
                "dracut-initqueue.service -> Initrd: dracut mount",
                "dracut-mount.service -> Initrd: dracut pre-pivot",
            ]
        );
        assert!(DracutStages::phase_units().is_sorted_by_key(|phase_unit| phase_unit.enters),);
        assert_eq!(
            DracutStages::starting_phase(SystemdManagerStage::Initrd),
            DracutPhase::InitrdPreUdev
        );
    }

    #[test]
    fn the_switch_root_leaves_any_initrd_phase_and_userspace_follows_systemd() {
        let milestones = [
            SystemdMilestone::ModulesLoaded,
            SystemdMilestone::SwitchRootStarted,
            SystemdMilestone::ManagerConnected,
            SystemdMilestone::ModulesLoaded,
        ];
        let entered: Vec<_> = milestones
            .into_iter()
            .scan(DracutPhase::InitrdMount, |current, milestone| {
                if let BootvinePhaseStep::Enters(entered) =
                    DracutStages::phase_after(*current, milestone)
                {
                    *current = entered;
                }
                Some(current.to_string())
            })
            .collect();
        assert_eq!(
            entered,
            [
                "Initrd: dracut mount",
                "Switch root",
                "Userspace: systemd-modules-load",
                "Userspace"
            ]
        );
    }

    #[test]
    fn a_phase_label_of_the_plain_systemd_timeline_is_not_a_dracut_phase() {
        assert_eq!("Initrd".parse::<DracutPhase>(), Err(UnknownDracutPhase));
        assert_eq!(
            "Initrd: dracut initqueue".parse(),
            Ok(DracutPhase::InitrdInitqueue)
        );
    }
}
