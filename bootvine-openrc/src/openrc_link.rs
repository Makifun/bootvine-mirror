use std::{
    convert::Infallible,
    future::{Future, pending, ready},
    io,
    path::{Path, PathBuf},
};

use bootvine_screen::{
    boot_model::{
        BootProgress, BootvineJobDirection, BootvineJobEnding, BootvineUnitDrawing,
        BootvineUnitProgress, ConsolePrompt, Phase, RunRequest, Scope,
    },
    phases::{console_handover::DisplayManager, viewer_succession::ConsoleSuccessor},
    screen_components::{
        password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
        watch_progress::StatusRelease,
    },
};
use bootvine_service_manager::{
    init_system_install::{HealthVerdict, InitramfsGenerator, InitramfsSupport, PackagedFile},
    service_manager::{BootFeed, ConsoleInteraction, SystemInstall, UnitVocabulary},
};
use futures::{Stream, StreamExt, TryStreamExt, stream};

use crate::{
    boot_feed::boot_change_stream,
    openrc_error::OpenrcError,
    openrc_install::{self, OpenrcHealthFinding, OpenrcInstallError},
    openrc_terms::{BootChange, ManagerVocabulary, OpenrcUnit, RootRequest},
    openrc_vocabulary::{BOOT_RUNLEVELS, PROMPTING_SERVICES, openrc_vocabulary},
    phases::console_handover::read_display_manager,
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

    type JobId = ();

    type JobType = ServiceState;

    type JobResult = ServiceState;

    type FailureReason = Infallible;

    fn named_unit(written_name: &str) -> OpenrcUnit {
        OpenrcUnit::Runlevel(written_name.to_owned())
    }

    fn unit_label(unit: &OpenrcUnit) -> String {
        unit.to_string()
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

    fn vocabulary(&self) -> ManagerVocabulary {
        openrc_vocabulary()
    }

    fn starting_phase(&self, scope: Scope, request: RunRequest) -> Phase {
        match (request, scope) {
            (RunRequest::Shutdown, _) => Phase::SystemShutdown,
            (RunRequest::Boot, Scope::User) => Phase::UserSessionStartup,
            (RunRequest::Boot, Scope::System) => Phase::StageTwoStartup,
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
        phase: Phase,
        _scope: Scope,
        _root: RootRequest,
    ) -> impl Stream<Item = Result<Vec<BootChange>, OpenrcError>> + use<> {
        boot_change_stream(self.paths.clone(), phase)
    }
}

impl ConsoleInteraction for OpenrcLink {
    fn password_requests(
        &self,
    ) -> impl Stream<Item = Result<Vec<PasswordRequest>, OpenrcError>> + use<> {
        stream::pending()
    }

    fn password_abandoned(
        &self,
        _deadline: PromptDeadline,
        _asker: PromptAsker,
    ) -> impl Future<Output = Result<(), OpenrcError>> + use<> {
        pending()
    }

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

    fn answer_password(&self, _answer: PasswordAnswer) -> impl Future<Output = io::Result<()>> {
        ready(Err(io::ErrorKind::Unsupported.into()))
    }

    fn console_successor(&self) -> impl Future<Output = Result<ConsoleSuccessor, OpenrcError>> {
        ready(Ok(ConsoleSuccessor::EarlierTerminal))
    }

    fn display_manager(&self) -> impl Future<Output = Result<DisplayManager, OpenrcError>> {
        ready(read_display_manager(&self.paths).map_err(OpenrcError::StateDirectory))
    }

    fn restore_status_output(&self) -> impl Future<Output = Result<(), OpenrcError>> {
        ready(Ok(()))
    }

    fn silence_status_output(&self) -> impl Future<Output = Result<(), OpenrcError>> {
        ready(Ok(()))
    }

    async fn quiet_status_output_during<Outer: From<OpenrcError>>(
        &self,
        watch: impl Future<Output = Result<StatusRelease, Outer>>,
    ) -> Result<(), Outer> {
        watch.await.map(drop)
    }
}

impl SystemInstall for OpenrcLink {
    type InstallError = OpenrcInstallError;

    type HealthFinding = OpenrcHealthFinding;

    fn packaged_files(&self, _prefix: &Path, binary_path: &str) -> Vec<PackagedFile> {
        openrc_install::packaged_files(binary_path)
    }

    fn packaged_directories(&self, _prefix: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    fn initramfs_support(&self) -> InitramfsSupport {
        InitramfsSupport::Unsupported
    }

    fn initramfs_hook_files(&self, _generator: InitramfsGenerator) -> Vec<PackagedFile> {
        Vec::new()
    }

    fn activate(&self) -> Result<(), OpenrcInstallError> {
        openrc_install::activate()
    }

    fn deactivate(&self, _prefix: &Path) -> Result<(), OpenrcInstallError> {
        openrc_install::deactivate()
    }

    fn reload_units(&self) -> Result<(), OpenrcInstallError> {
        Ok(())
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
