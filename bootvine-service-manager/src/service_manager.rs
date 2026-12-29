use std::{
    error::Error,
    fmt::{Debug, Display},
    future::{Future, pending, ready},
    hash::Hash,
    io,
    path::{Path, PathBuf},
};

use futures_core::Stream;
use futures_util::stream;

use crate::{
    boot_change::BootChange,
    boot_phase::{BootProgress, ConsolePrompt, RootRequest, RunRequest, Scope},
    console_answers::{ConsoleSuccessor, DisplayManager, StatusRelease},
    console_session_error::ConsoleSessionError,
    init_system_install::{HealthVerdict, InitramfsGenerator, InitramfsSupport, PackagedFile},
    install_error::InstallError,
    password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
    replayed_run::ReplayedRun,
    unit_facts::{
        BootvineJobDirection, BootvineJobEnding, BootvineKindTag, BootvineLabelSource,
        BootvineTrackedUnits, BootvineUnitDrawing, BootvineUnitMilestone, BootvineUnitProgress,
        BootvineUnitRole,
    },
};

pub trait UnitVocabulary: Clone + 'static {
    type UnitName: Clone + Debug + Display + Eq + Ord + Hash + 'static;
    type UnitState: Copy + Debug + Display + Eq + 'static;
    type JobType: Copy + Debug + Display + Eq + 'static;
    type JobResult: Copy + Debug + Display + Eq + 'static;
    type FailureReason: Clone + Debug + Display + Eq + 'static;
    type ManagerStage: Copy + Debug + Display + Eq + 'static;
    type Milestone: Copy + Debug + Display + Eq + 'static;
    type ManagerReport: Clone + Debug + Display + Eq + 'static;

    const SHUTDOWN_SUCCESSOR: &'static str;

    fn named_unit(written_name: &str) -> Self::UnitName;

    fn handoff_unit() -> Self::UnitName;

    #[must_use]
    fn shell_units() -> Vec<Self::UnitName> {
        Vec::new()
    }

    #[must_use]
    fn unit_milestones() -> Vec<BootvineUnitMilestone<Self>> {
        Vec::new()
    }

    #[must_use]
    fn tracked_units_after(_milestone: Self::Milestone) -> BootvineTrackedUnits {
        BootvineTrackedUnits::Kept
    }

    fn unit_label(unit: &Self::UnitName) -> impl Display {
        unit
    }

    fn unit_drawing(_unit: &Self::UnitName) -> BootvineUnitDrawing {
        BootvineUnitDrawing {
            role: BootvineUnitRole::Work,
            label_source: BootvineLabelSource::Name,
            kind_tag: BootvineKindTag::Untagged,
        }
    }

    fn unit_progress(state: Self::UnitState) -> BootvineUnitProgress;

    fn job_direction(job_type: Self::JobType) -> BootvineJobDirection;

    fn job_ending(result: Self::JobResult) -> BootvineJobEnding;
}

pub trait BootFeed: UnitVocabulary {
    type ManagerError: Error + From<ConsoleSessionError> + 'static;

    fn manager_stage(&self, scope: Scope, request: RunRequest) -> Self::ManagerStage;

    fn boot_progress(&self) -> impl Future<Output = Result<BootProgress, Self::ManagerError>>;

    fn boot_changes(
        &self,
        stage: Self::ManagerStage,
        scope: Scope,
        root: RootRequest<Self>,
        followed_units: Vec<Self::UnitName>,
    ) -> impl Stream<Item = Result<Vec<BootChange<Self>>, Self::ManagerError>> + use<Self>;
}

pub trait ConsoleInteraction: BootFeed {
    fn password_requests(
        &self,
    ) -> impl Stream<Item = Result<Vec<PasswordRequest>, Self::ManagerError>> + use<Self> {
        stream::pending()
    }

    fn password_abandoned(
        &self,
        _deadline: PromptDeadline,
        _asker: PromptAsker,
    ) -> impl Future<Output = Result<(), Self::ManagerError>> + use<Self> {
        pending()
    }

    fn console_prompt(&self) -> Result<ConsolePrompt, Self::ManagerError>;

    fn console_prompts(
        &self,
    ) -> impl Stream<Item = Result<ConsolePrompt, Self::ManagerError>> + use<Self>;

    fn answer_password(&self, _answer: PasswordAnswer) -> impl Future<Output = io::Result<()>> {
        ready(Err(io::ErrorKind::Unsupported.into()))
    }

    fn console_successor(
        &self,
    ) -> impl Future<Output = Result<ConsoleSuccessor, Self::ManagerError>> {
        ready(Ok(ConsoleSuccessor::EarlierTerminal))
    }

    fn display_manager(&self) -> impl Future<Output = Result<DisplayManager, Self::ManagerError>>;

    fn restore_status_output(&self) -> impl Future<Output = Result<(), Self::ManagerError>> {
        ready(Ok(()))
    }

    fn silence_status_output(&self) -> impl Future<Output = Result<(), Self::ManagerError>> {
        ready(Ok(()))
    }

    fn quiet_status_output_during<Outer: From<Self::ManagerError>>(
        &self,
        watch: impl Future<Output = Result<StatusRelease, Outer>>,
    ) -> impl Future<Output = Result<(), Outer>> {
        async { watch.await.map(drop) }
    }
}

pub trait RunReplay: BootFeed {
    type ReplayError: Error + 'static;

    fn replayed_run(
        &self,
        request: RunRequest,
        boots_back: usize,
    ) -> impl Future<Output = Result<ReplayedRun<Self>, Self::ReplayError>>;
}

pub trait SystemInstall {
    type InstallError: Error + From<InstallError> + 'static;
    type HealthFinding: Display;

    fn packaged_files(&self, prefix: &Path, binary_path: &str) -> Vec<PackagedFile>;

    fn packaged_directories(&self, _prefix: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    fn initramfs_support(&self) -> InitramfsSupport {
        InitramfsSupport::Unsupported
    }

    fn initramfs_hook_files(&self, _generator: InitramfsGenerator) -> Vec<PackagedFile> {
        Vec::new()
    }

    fn activate(&self) -> Result<(), Self::InstallError>;

    fn deactivate(&self, prefix: &Path) -> Result<(), Self::InstallError>;

    fn reload_units(&self) -> Result<(), Self::InstallError> {
        Ok(())
    }

    fn preview_shutdown_on_console(&self) -> Result<(), Self::InstallError>;

    fn health_findings(
        &self,
        running_version: &'static str,
    ) -> Result<Vec<Self::HealthFinding>, Self::InstallError>;

    fn health_verdict(finding: &Self::HealthFinding) -> HealthVerdict;
}

pub trait ServiceManager: ConsoleInteraction + SystemInstall + RunReplay {}

impl<Manager: ConsoleInteraction + SystemInstall + RunReplay> ServiceManager for Manager {}
