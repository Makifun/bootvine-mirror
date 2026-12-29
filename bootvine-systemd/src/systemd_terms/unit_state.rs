use std::fmt::{self, Display, Formatter};

use bootvine_screen::screen_glyphs::nerd_icons::{
    AUTOMOUNT_ICON, DEVICE_ICON, MOUNT_ICON, PATH_ICON, SCOPE_ICON, SERVICE_ICON, SLICE_ICON,
    SOCKET_ICON, SWAP_ICON, TARGET_ICON, TIMER_ICON,
};
use bootvine_service_manager::unit_facts::{
    BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
    BootvineUnitDrawing, BootvineUnitProgress, BootvineUnitRole, JobFailure,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveState {
    Active,
    Reloading,
    Inactive,
    Failed,
    Activating,
    Deactivating,
    Maintenance,
    Refreshing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnrecognisedActiveState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobResult {
    Done,
    Canceled,
    Timeout,
    Failed,
    Dependency,
    Skipped,
    Invalid,
    Assert,
    Unsupported,
    Collected,
    Once,
    Frozen,
    Concurrency,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobType {
    Start,
    VerifyActive,
    Stop,
    Reload,
    ReloadOrStart,
    Restart,
    TryRestart,
    TryReload,
    Nop,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitKind {
    Service,
    Target,
    Socket,
    Mount,
    Automount,
    Device,
    Swap,
    Path,
    Timer,
    Slice,
    Scope,
    Other,
}

impl From<UnitKind> for BootvineKindTag {
    fn from(kind: UnitKind) -> Self {
        match kind {
            UnitKind::Other => Self::Untagged,
            UnitKind::Service => Self::Tagged {
                word: "Service",
                nerd_icon: SERVICE_ICON,
            },
            UnitKind::Target => Self::Tagged {
                word: "Target",
                nerd_icon: TARGET_ICON,
            },
            UnitKind::Socket => Self::Tagged {
                word: "Socket",
                nerd_icon: SOCKET_ICON,
            },
            UnitKind::Mount => Self::Tagged {
                word: "Mount",
                nerd_icon: MOUNT_ICON,
            },
            UnitKind::Automount => Self::Tagged {
                word: "Automount",
                nerd_icon: AUTOMOUNT_ICON,
            },
            UnitKind::Device => Self::Tagged {
                word: "Device",
                nerd_icon: DEVICE_ICON,
            },
            UnitKind::Swap => Self::Tagged {
                word: "Swap",
                nerd_icon: SWAP_ICON,
            },
            UnitKind::Path => Self::Tagged {
                word: "Path",
                nerd_icon: PATH_ICON,
            },
            UnitKind::Timer => Self::Tagged {
                word: "Timer",
                nerd_icon: TIMER_ICON,
            },
            UnitKind::Slice => Self::Tagged {
                word: "Slice",
                nerd_icon: SLICE_ICON,
            },
            UnitKind::Scope => Self::Tagged {
                word: "Scope",
                nerd_icon: SCOPE_ICON,
            },
        }
    }
}

impl From<UnitKind> for BootvineUnitDrawing {
    fn from(kind: UnitKind) -> Self {
        Self {
            role: match kind {
                UnitKind::Target => BootvineUnitRole::Milestone,
                UnitKind::Service
                | UnitKind::Socket
                | UnitKind::Mount
                | UnitKind::Automount
                | UnitKind::Device
                | UnitKind::Swap
                | UnitKind::Path
                | UnitKind::Timer
                | UnitKind::Slice
                | UnitKind::Scope
                | UnitKind::Other => BootvineUnitRole::Work,
            },
            label_source: match kind {
                UnitKind::Device | UnitKind::Mount | UnitKind::Swap | UnitKind::Automount => {
                    BootvineLabelSource::Description
                }
                UnitKind::Service
                | UnitKind::Target
                | UnitKind::Socket
                | UnitKind::Path
                | UnitKind::Timer
                | UnitKind::Slice
                | UnitKind::Scope
                | UnitKind::Other => BootvineLabelSource::Name,
            },
            kind_tag: BootvineKindTag::from(kind),
        }
    }
}

impl From<ActiveState> for BootvineUnitProgress {
    fn from(state: ActiveState) -> Self {
        match state {
            ActiveState::Inactive => Self::NotStarted,
            ActiveState::Activating => Self::Starting,
            ActiveState::Active => Self::Started,
            ActiveState::Deactivating
            | ActiveState::Reloading
            | ActiveState::Maintenance
            | ActiveState::Refreshing => Self::Changing,
            ActiveState::Failed => Self::Failed,
        }
    }
}

impl From<JobType> for BootvineJobDirection {
    fn from(job_type: JobType) -> Self {
        match job_type {
            JobType::Start
            | JobType::VerifyActive
            | JobType::Reload
            | JobType::ReloadOrStart
            | JobType::Restart
            | JobType::TryRestart
            | JobType::TryReload
            | JobType::Nop => Self::Start,
            JobType::Stop => Self::Stop,
            JobType::Unknown => Self::Unknown,
        }
    }
}

impl From<JobResult> for BootvineJobEnding {
    fn from(result: JobResult) -> Self {
        match result {
            JobResult::Done => Self::Done,
            JobResult::Skipped
            | JobResult::Canceled
            | JobResult::Collected
            | JobResult::Unsupported
            | JobResult::Once
            | JobResult::Frozen
            | JobResult::Concurrency
            | JobResult::Unknown => Self::Dropped,
            JobResult::Failed | JobResult::Invalid | JobResult::Assert => {
                Self::Failed(JobFailure::Failed)
            }
            JobResult::Timeout => Self::Failed(JobFailure::Timeout),
            JobResult::Dependency => Self::Failed(JobFailure::Dependency),
        }
    }
}

impl UnitKind {
    #[must_use]
    pub fn suffix(self) -> Option<&'static str> {
        match self {
            Self::Other => None,
            Self::Service => Some("service"),
            Self::Target => Some("target"),
            Self::Socket => Some("socket"),
            Self::Mount => Some("mount"),
            Self::Automount => Some("automount"),
            Self::Device => Some("device"),
            Self::Swap => Some("swap"),
            Self::Path => Some("path"),
            Self::Timer => Some("timer"),
            Self::Slice => Some("slice"),
            Self::Scope => Some("scope"),
        }
    }
}

impl From<&str> for UnitKind {
    fn from(unit_name: &str) -> Self {
        match unit_name.rsplit_once('.').map(|(_, suffix)| suffix) {
            Some("service") => Self::Service,
            Some("target") => Self::Target,
            Some("socket") => Self::Socket,
            Some("mount") => Self::Mount,
            Some("automount") => Self::Automount,
            Some("device") => Self::Device,
            Some("swap") => Self::Swap,
            Some("path") => Self::Path,
            Some("timer") => Self::Timer,
            Some("slice") => Self::Slice,
            Some("scope") => Self::Scope,
            _ => Self::Other,
        }
    }
}

impl TryFrom<&str> for ActiveState {
    type Error = UnrecognisedActiveState;

    fn try_from(state_name: &str) -> Result<Self, UnrecognisedActiveState> {
        match state_name {
            "active" => Ok(Self::Active),
            "reloading" => Ok(Self::Reloading),
            "inactive" => Ok(Self::Inactive),
            "failed" => Ok(Self::Failed),
            "activating" => Ok(Self::Activating),
            "deactivating" => Ok(Self::Deactivating),
            "maintenance" => Ok(Self::Maintenance),
            "refreshing" => Ok(Self::Refreshing),
            _ => Err(UnrecognisedActiveState),
        }
    }
}

impl From<&str> for JobResult {
    fn from(result_name: &str) -> Self {
        match result_name {
            "done" => Self::Done,
            "canceled" => Self::Canceled,
            "timeout" => Self::Timeout,
            "failed" => Self::Failed,
            "dependency" => Self::Dependency,
            "skipped" => Self::Skipped,
            "invalid" => Self::Invalid,
            "assert" => Self::Assert,
            "unsupported" => Self::Unsupported,
            "collected" => Self::Collected,
            "once" => Self::Once,
            "frozen" => Self::Frozen,
            "concurrency" => Self::Concurrency,
            _ => Self::Unknown,
        }
    }
}

impl From<&str> for JobType {
    fn from(type_name: &str) -> Self {
        match type_name {
            "start" => Self::Start,
            "verify-active" => Self::VerifyActive,
            "stop" => Self::Stop,
            "reload" => Self::Reload,
            "reload-or-start" => Self::ReloadOrStart,
            "restart" => Self::Restart,
            "try-restart" => Self::TryRestart,
            "try-reload" => Self::TryReload,
            "nop" => Self::Nop,
            _ => Self::Unknown,
        }
    }
}

impl Display for ActiveState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Active => "active",
            Self::Reloading => "reloading",
            Self::Inactive => "inactive",
            Self::Failed => "failed",
            Self::Activating => "activating",
            Self::Deactivating => "deactivating",
            Self::Maintenance => "maintenance",
            Self::Refreshing => "refreshing",
        })
    }
}

impl Display for JobType {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Start => "start",
            Self::VerifyActive => "verify-active",
            Self::Stop => "stop",
            Self::Reload => "reload",
            Self::ReloadOrStart => "reload-or-start",
            Self::Restart => "restart",
            Self::TryRestart => "try-restart",
            Self::TryReload => "try-reload",
            Self::Nop => "nop",
            Self::Unknown => "unknown",
        })
    }
}

impl Display for JobResult {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Done => "done",
            Self::Canceled => "canceled",
            Self::Timeout => "timeout",
            Self::Failed => "failed",
            Self::Dependency => "dependency",
            Self::Skipped => "skipped",
            Self::Invalid => "invalid",
            Self::Assert => "assert",
            Self::Unsupported => "unsupported",
            Self::Collected => "collected",
            Self::Once => "once",
            Self::Frozen => "frozen",
            Self::Concurrency => "concurrency",
            Self::Unknown => "unknown",
        })
    }
}
