use std::{
    convert::Infallible,
    future::{Future, ready},
    path::Path,
};

use bootvine_screen::{
    boot_model::{
        BootProgress, BootvineJobDirection, BootvineJobEnding, BootvineUnitDrawing,
        BootvineUnitProgress, ConsolePrompt, RunRequest, Scope,
    },
    phases::console_handover::DisplayManager,
};
use bootvine_service_manager::{
    init_system_install::{HealthVerdict, PackagedFile},
    replayed_run::ReplayedRun,
    service_manager::{BootFeed, ConsoleInteraction, RunReplay, SystemInstall, UnitVocabulary},
};
use futures::{Stream, StreamExt, TryStreamExt, stream};

use crate::{
    boot_feed::boot_change_stream,
    openrc_error::OpenrcError,
    openrc_install::{self, OpenrcHealthFinding, OpenrcInstallError},
    openrc_runlevels::OpenrcStage,
    openrc_terms::{BootChange, OpenrcUnit, RootRequest},
    openrc_vocabulary::{BOOT_RUNLEVELS, PROMPTING_SERVICES},
    phases::{
        console_handover::{HANDOFF_SERVICE, read_display_manager},
        system_shutdown::SHUTDOWN_SUCCESSOR,
    },
    state_directory::{
        OpenrcPaths, Runlevel, RunlevelChange, ServiceState, StateSnapshot, read_snapshot,
        state_changes,
    },
};

#[derive(Clone, Debug, Default)]
pub struct OpenrcLink {
    paths: OpenrcPaths,
}

impl From<&StateSnapshot> for ConsolePrompt {
    fn from(snapshot: &StateSnapshot) -> Self {
        if PROMPTING_SERVICES
            .iter()
            .any(|service| snapshot.service_state(service) == ServiceState::Starting)
        {
            Self::Showing
        } else {
            Self::Absent
        }
    }
}

impl From<&StateSnapshot> for BootProgress {
    fn from(snapshot: &StateSnapshot) -> Self {
        let last_runlevel = BOOT_RUNLEVELS[BOOT_RUNLEVELS.len() - 1];
        match (&snapshot.runlevel, snapshot.change) {
            (Runlevel::Named(runlevel), RunlevelChange::Settled) if runlevel == last_runlevel => {
                Self::Finished
            }
            _ => Self::InProgress,
        }
    }
}

impl UnitVocabulary for OpenrcLink {
    type UnitName = OpenrcUnit;

    type UnitState = ServiceState;

    type JobType = ServiceState;

    type JobResult = ServiceState;

    type FailureReason = Infallible;

    type ManagerStage = OpenrcStage;

    type Milestone = Infallible;

    type ManagerReport = Infallible;

    const SHUTDOWN_SUCCESSOR: &'static str = SHUTDOWN_SUCCESSOR;

    fn handoff_unit() -> OpenrcUnit {
        OpenrcUnit::Service(HANDOFF_SERVICE.to_owned())
    }

    fn named_unit(written_name: &str) -> OpenrcUnit {
        OpenrcUnit::Runlevel(written_name.to_owned())
    }

    fn unit_drawing(unit: &OpenrcUnit) -> BootvineUnitDrawing {
        BootvineUnitDrawing::from(unit)
    }

    fn unit_progress(state: ServiceState) -> BootvineUnitProgress {
        BootvineUnitProgress::from(state)
    }

    fn job_direction(entered_state: ServiceState) -> BootvineJobDirection {
        BootvineJobDirection::from(entered_state)
    }

    fn job_ending(reached_state: ServiceState) -> BootvineJobEnding {
        BootvineJobEnding::from(reached_state)
    }
}

impl BootFeed for OpenrcLink {
    type ManagerError = OpenrcError;

    fn manager_stage(&self, scope: Scope, request: RunRequest) -> OpenrcStage {
        match (request, scope) {
            (RunRequest::Shutdown, _) => OpenrcStage::Shutdown,
            (RunRequest::Boot, Scope::User) => OpenrcStage::UserServices,
            (RunRequest::Boot, Scope::System) => OpenrcStage::Boot,
        }
    }

    fn boot_progress(&self) -> impl Future<Output = Result<BootProgress, OpenrcError>> {
        ready(
            read_snapshot(&self.paths)
                .map(|snapshot| BootProgress::from(&snapshot))
                .map_err(OpenrcError::StateDirectory),
        )
    }

    fn boot_changes(
        &self,
        stage: OpenrcStage,
        _scope: Scope,
        _root: RootRequest,
        _followed_units: Vec<OpenrcUnit>,
    ) -> impl Stream<Item = Result<Vec<BootChange>, OpenrcError>> + use<> {
        boot_change_stream(self.paths.clone(), stage)
    }
}

impl ConsoleInteraction for OpenrcLink {
    fn console_prompt(&self) -> Result<ConsolePrompt, OpenrcError> {
        let snapshot = read_snapshot(&self.paths).map_err(OpenrcError::StateDirectory)?;
        Ok(ConsolePrompt::from(&snapshot))
    }

    fn console_prompts(&self) -> impl Stream<Item = Result<ConsolePrompt, OpenrcError>> + use<> {
        let paths = self.paths.clone();
        let followed_prompts = state_changes(&paths).map(|state_change_events| {
            state_change_events.map(move |state_change| {
                state_change?;
                let snapshot = read_snapshot(&paths).map_err(OpenrcError::StateDirectory)?;
                Ok(ConsolePrompt::from(&snapshot))
            })
        });
        stream::once(ready(followed_prompts.map_err(OpenrcError::Watch))).try_flatten()
    }

    fn display_manager(&self) -> impl Future<Output = Result<DisplayManager, OpenrcError>> {
        ready(read_display_manager(&self.paths).map_err(OpenrcError::StateDirectory))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("OpenRC keeps no record of earlier boots to replay")]
pub struct OpenrcReplayError;

impl RunReplay for OpenrcLink {
    type ReplayError = OpenrcReplayError;

    fn replayed_run(
        &self,
        _request: RunRequest,
        _boots_back: usize,
    ) -> impl Future<Output = Result<ReplayedRun<Self>, OpenrcReplayError>> {
        ready(Err(OpenrcReplayError))
    }
}

impl SystemInstall for OpenrcLink {
    type InstallError = OpenrcInstallError;

    type HealthFinding = OpenrcHealthFinding;

    fn packaged_files(&self, _prefix: &Path, binary_path: &str) -> Vec<PackagedFile> {
        openrc_install::packaged_files(binary_path)
    }

    fn activate(&self) -> Result<(), OpenrcInstallError> {
        openrc_install::activate()
    }

    fn deactivate(&self, _prefix: &Path) -> Result<(), OpenrcInstallError> {
        openrc_install::deactivate()
    }

    fn preview_shutdown_on_console(&self) -> Result<(), OpenrcInstallError> {
        Err(OpenrcInstallError::ConsolePreviewUnsupported)
    }

    fn health_findings(
        &self,
        _running_version: &'static str,
    ) -> Result<Vec<OpenrcHealthFinding>, OpenrcInstallError> {
        Ok(openrc_install::health_findings())
    }

    fn health_verdict(finding: &OpenrcHealthFinding) -> HealthVerdict {
        finding.verdict()
    }
}
