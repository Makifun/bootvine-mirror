use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemdManagerStage {
    Initrd,
    Userspace,
    Shutdown,
    UserManager,
}

const EVERY_STAGE: [SystemdManagerStage; 4] = [
    SystemdManagerStage::Initrd,
    SystemdManagerStage::Userspace,
    SystemdManagerStage::Shutdown,
    SystemdManagerStage::UserManager,
];

impl Display for SystemdManagerStage {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Initrd => "initrd",
            Self::Userspace => "userspace",
            Self::Shutdown => "shutdown",
            Self::UserManager => "user-manager",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("systemd's manager has no such stage")]
pub struct UnrecognisedManagerStage;

impl FromStr for SystemdManagerStage {
    type Err = UnrecognisedManagerStage;

    fn from_str(written_stage: &str) -> Result<Self, UnrecognisedManagerStage> {
        EVERY_STAGE
            .into_iter()
            .find(|stage| stage.to_string() == written_stage)
            .ok_or(UnrecognisedManagerStage)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemdMilestone {
    ManagerConnected,
    ModulesLoaded,
    SwitchRootStarted,
}

impl Display for SystemdMilestone {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ManagerConnected => "manager connected",
            Self::ModulesLoaded => "modules loaded",
            Self::SwitchRootStarted => "switch root started",
        })
    }
}
