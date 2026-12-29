use std::{error::Error, fmt, str::FromStr};

use derive_where::derive_where;
use serde::{Deserialize, Serialize};

use crate::service_manager::UnitVocabulary;

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum RootRequest<Manager: UnitVocabulary> {
    Named(Manager::UnitName),
    ManagerDefault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    System,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Phase {
    InitrdModuleLoading,
    InitrdStartup,
    RealRootSwitch,
    StageTwoModuleLoading,
    StageTwoStartup,
    ConsoleHandover,
    SystemShutdown,
    UserSessionStartup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunRequest {
    Boot,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootProgress {
    InProgress,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsolePrompt {
    Showing,
    Absent,
}

impl Phase {
    const ALL: [Self; 8] = [
        Self::InitrdModuleLoading,
        Self::InitrdStartup,
        Self::RealRootSwitch,
        Self::StageTwoModuleLoading,
        Self::StageTwoStartup,
        Self::ConsoleHandover,
        Self::SystemShutdown,
        Self::UserSessionStartup,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::InitrdModuleLoading => "Initrd: systemd-modules-load",
            Self::InitrdStartup => "Initrd",
            Self::RealRootSwitch => "Root switch",
            Self::StageTwoModuleLoading => "Stage 2: systemd-modules-load",
            Self::StageTwoStartup => "Stage 2",
            Self::ConsoleHandover => "Hand-over",
            Self::SystemShutdown => "Shutdown",
            Self::UserSessionStartup => "User",
        }
    }

    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::InitrdModuleLoading => "Loads the kernel modules listed for the initrd",
            Self::InitrdStartup => "Devices appear, the root file system is unlocked and mounted",
            Self::RealRootSwitch => "systemd re-executes itself from the root file system",
            Self::StageTwoModuleLoading => "Loads the kernel modules listed for the system",
            Self::StageTwoStartup => "Mounts, network and services up to the default target",
            Self::ConsoleHandover => "The display manager or a login prompt takes the console",
            Self::SystemShutdown => "Services stop, then file systems unmount",
            Self::UserSessionStartup => "Services of the user session up to its default target",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPhaseLabel;

impl fmt::Display for UnknownPhaseLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("no phase has this label")
    }
}

impl Error for UnknownPhaseLabel {}

impl FromStr for Phase {
    type Err = UnknownPhaseLabel;

    fn from_str(label: &str) -> Result<Self, UnknownPhaseLabel> {
        Self::ALL
            .into_iter()
            .find(|phase| phase.label() == label)
            .ok_or(UnknownPhaseLabel)
    }
}
