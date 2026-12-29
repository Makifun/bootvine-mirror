use std::{
    error::Error,
    fmt::{Debug, Display},
    future::Future,
    hash::Hash,
    io,
    path::{Path, PathBuf},
};

use futures_core::Stream;

use crate::{
    boot_change::BootChange,
    boot_phase::{BootProgress, ConsolePrompt, Phase, RootRequest, RunRequest, Scope},
    console_answers::{ConsoleSuccessor, DisplayManager, StatusRelease},
    console_session_error::ConsoleSessionError,
    init_system_install::{HealthVerdict, InitramfsGenerator, InitramfsSupport, PackagedFile},
    install_error::InstallError,
    manager_vocabulary::ManagerVocabulary,
    password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
    unit_facts::{
        BootvineJobDirection, BootvineJobEnding, BootvineUnitDrawing, BootvineUnitProgress,
    },
};

pub trait UnitVocabulary: Clone + 'static {
    type UnitName: Clone + Debug + Display + Eq + Ord + Hash + 'static;
    type UnitState: Copy + Debug + Eq + 'static;
    type JobId: Copy + Debug + Eq + 'static;
    type JobType: Copy + Debug + Eq + 'static;
    type JobResult: Copy + Debug + Eq + 'static;
    type FailureReason: Clone + Debug + Display + Eq + 'static;

    fn named_unit(written_name: &str) -> Self::UnitName;

    fn unit_label(unit: &Self::UnitName) -> String;

    fn unit_drawing(unit: &Self::UnitName) -> BootvineUnitDrawing;

    fn unit_progress(state: Self::UnitState) -> BootvineUnitProgress;

    fn job_direction(job_type: Self::JobType) -> BootvineJobDirection;

    fn job_ending(result: Self::JobResult) -> BootvineJobEnding;
}

pub trait BootFeed: UnitVocabulary {
    type ManagerError: Error + From<ConsoleSessionError> + 'static;

    fn vocabulary(&self) -> ManagerVocabulary<Self>;

    fn starting_phase(&self, scope: Scope, request: RunRequest) -> Phase;

    fn boot_progress(&self) -> impl Future<Output = Result<BootProgress, Self::ManagerError>>;

    fn boot_changes(
        &self,
        phase: Phase,
        scope: Scope,
        root: RootRequest<Self>,
    ) -> impl Stream<Item = Result<Vec<BootChange<Self>>, Self::ManagerError>> + use<Self>;
}

pub trait ConsoleInteraction: BootFeed {
    fn password_requests(
        &self,
    ) -> impl Stream<Item = Result<Vec<PasswordRequest>, Self::ManagerError>> + use<Self>;

    fn password_abandoned(
        &self,
        deadline: PromptDeadline,
        asker: PromptAsker,
    ) -> impl Future<Output = Result<(), Self::ManagerError>> + use<Self>;

    fn console_prompt(&self) -> Result<ConsolePrompt, Self::ManagerError>;

    fn console_prompts(
        &self,
    ) -> impl Stream<Item = Result<ConsolePrompt, Self::ManagerError>> + use<Self>;

    fn answer_password(&self, answer: PasswordAnswer) -> impl Future<Output = io::Result<()>>;

    fn console_successor(
        &self,
    ) -> impl Future<Output = Result<ConsoleSuccessor, Self::ManagerError>>;

    fn display_manager(&self) -> impl Future<Output = Result<DisplayManager, Self::ManagerError>>;

    fn restore_status_output(&self) -> impl Future<Output = Result<(), Self::ManagerError>>;

    fn silence_status_output(&self) -> impl Future<Output = Result<(), Self::ManagerError>>;

    fn quiet_status_output_during<Outer: From<Self::ManagerError>>(
        &self,
        watch: impl Future<Output = Result<StatusRelease, Outer>>,
    ) -> impl Future<Output = Result<(), Outer>>;
}

pub trait SystemInstall {
    type InstallError: Error + From<InstallError> + 'static;
    type HealthFinding: Display;

    fn packaged_files(&self, prefix: &Path, binary_path: &str) -> Vec<PackagedFile>;

    fn packaged_directories(&self, prefix: &Path) -> Vec<PathBuf>;

    fn initramfs_support(&self) -> InitramfsSupport;

    fn initramfs_hook_files(&self, generator: InitramfsGenerator) -> Vec<PackagedFile>;

    fn activate(&self) -> Result<(), Self::InstallError>;

    fn deactivate(&self, prefix: &Path) -> Result<(), Self::InstallError>;

    fn reload_units(&self) -> Result<(), Self::InstallError>;

    fn health_findings(
        &self,
        running_version: &'static str,
    ) -> Result<Vec<Self::HealthFinding>, Self::InstallError>;

    fn health_verdict(finding: &Self::HealthFinding) -> HealthVerdict;
}

pub trait ServiceManager: ConsoleInteraction + SystemInstall {}

impl<Manager: ConsoleInteraction + SystemInstall> ServiceManager for Manager {}
