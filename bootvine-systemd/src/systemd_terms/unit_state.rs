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
    Activating,
    Active,
    Deactivating,
    Reloading,
    Failed,
    Inactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobResult {
    Done,
    Skipped,
    Canceled,
    Collected,
    Timeout,
    Dependency,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobType {
    Stop,
    Unknown,
    Start,
    Restart,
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
            ActiveState::Deactivating | ActiveState::Reloading => Self::Changing,
            ActiveState::Failed => Self::Failed,
        }
    }
}

impl From<JobType> for BootvineJobDirection {
    fn from(job_type: JobType) -> Self {
        match job_type {
            JobType::Start | JobType::Restart => Self::Start,
            JobType::Stop => Self::Stop,
            JobType::Unknown => Self::Unknown,
        }
    }
}

impl From<JobResult> for BootvineJobEnding {
    fn from(result: JobResult) -> Self {
        match result {
            JobResult::Done => Self::Done,
            JobResult::Skipped | JobResult::Canceled | JobResult::Collected => Self::Dropped,
            JobResult::Failed => Self::Failed(JobFailure::Failed),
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

impl From<&str> for ActiveState {
    fn from(state_name: &str) -> Self {
        match state_name {
            "activating" => Self::Activating,
            "active" => Self::Active,
            "deactivating" => Self::Deactivating,
            "reloading" => Self::Reloading,
            "failed" => Self::Failed,
            _ => Self::Inactive,
        }
    }
}

impl From<&str> for JobResult {
    fn from(result_name: &str) -> Self {
        match result_name {
            "done" => Self::Done,
            "skipped" => Self::Skipped,
            "canceled" => Self::Canceled,
            "collected" => Self::Collected,
            "timeout" => Self::Timeout,
            "dependency" => Self::Dependency,
            _ => Self::Failed,
        }
    }
}

impl From<&str> for JobType {
    fn from(type_name: &str) -> Self {
        match type_name {
            "stop" => Self::Stop,
            "restart" => Self::Restart,
            _ => Self::Start,
        }
    }
}
