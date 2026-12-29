use std::fmt::{self, Display, Formatter};

use bootvine_screen::screen_glyphs::nerd_icons::{SERVICE_ICON, TARGET_ICON};
use bootvine_service_manager::{
    boot_change, boot_phase, manager_vocabulary, unit_facts,
    unit_facts::{
        BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
        BootvineUnitDrawing, BootvineUnitProgress, BootvineUnitRole, JobFailure,
    },
};

use crate::{openrc_link::OpenrcLink, state_directory::ServiceState};

pub(crate) type BootChange = boot_change::BootChange<OpenrcLink>;
pub(crate) type UnitFacts = unit_facts::UnitFacts<OpenrcLink>;
pub(crate) type Activity = unit_facts::Activity<OpenrcLink>;
pub(crate) type RootRequest = boot_phase::RootRequest<OpenrcLink>;
pub(crate) type ManagerVocabulary = manager_vocabulary::ManagerVocabulary<OpenrcLink>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpenrcUnit {
    Service(String),
    Runlevel(String),
}

impl Display for OpenrcUnit {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Service(name) | Self::Runlevel(name) => formatter.write_str(name),
        }
    }
}

impl From<&OpenrcUnit> for BootvineUnitDrawing {
    fn from(unit: &OpenrcUnit) -> Self {
        match unit {
            OpenrcUnit::Service(_) => Self {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Service",
                    nerd_icon: SERVICE_ICON,
                },
            },
            OpenrcUnit::Runlevel(_) => Self {
                role: BootvineUnitRole::Milestone,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Runlevel",
                    nerd_icon: TARGET_ICON,
                },
            },
        }
    }
}

impl From<ServiceState> for BootvineUnitProgress {
    fn from(state: ServiceState) -> Self {
        match state {
            ServiceState::Stopped => Self::NotStarted,
            ServiceState::Starting => Self::Starting,
            ServiceState::Started | ServiceState::Inactive => Self::Started,
            ServiceState::Stopping => Self::Changing,
            ServiceState::Failed => Self::Failed,
        }
    }
}

impl From<ServiceState> for BootvineJobDirection {
    fn from(entered_state: ServiceState) -> Self {
        match entered_state {
            ServiceState::Starting => Self::Start,
            ServiceState::Stopping => Self::Stop,
            ServiceState::Stopped
            | ServiceState::Inactive
            | ServiceState::Started
            | ServiceState::Failed => Self::Unknown,
        }
    }
}

impl From<ServiceState> for BootvineJobEnding {
    fn from(reached_state: ServiceState) -> Self {
        match reached_state {
            ServiceState::Started | ServiceState::Inactive | ServiceState::Stopped => Self::Done,
            ServiceState::Failed => Self::Failed(JobFailure::Failed),
            ServiceState::Starting | ServiceState::Stopping => Self::Dropped,
        }
    }
}
