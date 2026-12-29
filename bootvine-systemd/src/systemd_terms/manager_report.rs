use std::fmt::{self, Display, Formatter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemState {
    Initializing,
    Starting,
    Running,
    Degraded,
    Maintenance,
    Stopping,
    Offline,
    Unknown,
}

impl From<&str> for SystemState {
    fn from(state_name: &str) -> Self {
        match state_name {
            "initializing" => Self::Initializing,
            "starting" => Self::Starting,
            "running" => Self::Running,
            "degraded" => Self::Degraded,
            "maintenance" => Self::Maintenance,
            "stopping" => Self::Stopping,
            "offline" => Self::Offline,
            _ => Self::Unknown,
        }
    }
}

impl Display for SystemState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Initializing => "initializing",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Degraded => "degraded",
            Self::Maintenance => "maintenance",
            Self::Stopping => "stopping",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemdManagerReport {
    pub system_state: SystemState,
    pub queued_jobs: u32,
    pub installed_jobs: u32,
    pub failed_units: u32,
}

impl Display for SystemdManagerReport {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "SystemState={} NJobs={} NInstalledJobs={} NFailedUnits={}",
            self.system_state, self.queued_jobs, self.installed_jobs, self.failed_units
        )
    }
}
