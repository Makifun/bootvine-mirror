use std::{
    fmt::Display,
    future::{Future, ready},
    io,
    path::{Path, PathBuf},
};

use bootvine_screen::{
    boot_model::{BootProgress, BootvineTrackedUnits, ConsolePrompt, RunRequest, Scope},
    phases::{console_handover::DisplayManager, viewer_succession::ConsoleSuccessor},
    screen_components::{
        password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
        watch_progress::StatusRelease,
    },
};
use bootvine_service_manager::{
    init_system_install::{HealthVerdict, InitramfsGenerator, InitramfsSupport, PackagedFile},
    replayed_run::ReplayedRun,
    service_manager::{BootFeed, ConsoleInteraction, RunReplay, SystemInstall, UnitVocabulary},
    unit_facts::{
        BootvineJobDirection, BootvineJobEnding, BootvineUnitDrawing, BootvineUnitProgress,
    },
};
use futures::{FutureExt, Stream, StreamExt, stream};

use crate::{
    boot_feed::boot_change_stream,
    failure_reason::FailureReason,
    link_error::{LinkError, LinkFailure},
    password_agent::{console_prompt, password_request_stream, send_answer, until_abandoned},
    phases::{
        console_handover::{HANDOFF_UNIT, queried_display_manager},
        kernel_module_loading::MODULE_LOADING_UNIT,
        maintenance_shell::SHELL_UNITS,
        real_root_switch::INITRD_RELEASE,
        system_shutdown::SHUTDOWN_SUCCESSOR,
        viewer_succession::queried_console_successor,
    },
    replayed_boot::{ReplayError, replayed_run},
    status_output::{change_status_output, restore_status_after_watch},
    systemd_bus::{BusConnection, StatusOutput},
    systemd_install::{self, SystemdHealthFinding, SystemdInstallError},
    systemd_terms::{
        ActiveState, BootChange, BootvineUnitKey, BootvineUnitMilestone, JobResult, JobType,
        ManagerInstance, RootRequest, SystemdManagerReport, SystemdManagerStage, SystemdMilestone,
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemdLink;

async fn queried_boot_progress() -> Result<BootProgress, LinkFailure> {
    BusConnection::open(Scope::System)
        .await?
        .boot_progress()
        .await
}

impl UnitVocabulary for SystemdLink {
    type UnitName = BootvineUnitKey;

    type UnitState = ActiveState;

    type JobType = JobType;

    type JobResult = JobResult;

    type FailureReason = FailureReason;

    type ManagerStage = SystemdManagerStage;

    type Milestone = SystemdMilestone;

    type ManagerReport = SystemdManagerReport;

    const SHUTDOWN_SUCCESSOR: &'static str = SHUTDOWN_SUCCESSOR;

    fn named_unit(written_name: &str) -> BootvineUnitKey {
        ManagerInstance::System.unit_named(written_name)
    }

    fn handoff_unit() -> BootvineUnitKey {
        ManagerInstance::System.unit_named(HANDOFF_UNIT)
    }

    fn shell_units() -> Vec<BootvineUnitKey> {
        SHELL_UNITS
            .map(|shell_unit| ManagerInstance::System.unit_named(shell_unit))
            .to_vec()
    }

    fn unit_milestones() -> Vec<BootvineUnitMilestone> {
        vec![BootvineUnitMilestone {
            unit: ManagerInstance::System.unit_named(MODULE_LOADING_UNIT),
            milestone: SystemdMilestone::ModulesLoaded,
        }]
    }

    fn tracked_units_after(milestone: SystemdMilestone) -> BootvineTrackedUnits {
        match milestone {
            SystemdMilestone::SwitchRootStarted => BootvineTrackedUnits::Forgotten,
            SystemdMilestone::ManagerConnected | SystemdMilestone::ModulesLoaded => {
                BootvineTrackedUnits::Kept
            }
        }
    }

    fn unit_label(unit: &BootvineUnitKey) -> impl Display {
        unit.name.short_label()
    }

    fn unit_drawing(unit: &BootvineUnitKey) -> BootvineUnitDrawing {
        BootvineUnitDrawing::from(unit.name.kind())
    }

    fn unit_progress(state: ActiveState) -> BootvineUnitProgress {
        BootvineUnitProgress::from(state)
    }

    fn job_direction(job_type: JobType) -> BootvineJobDirection {
        BootvineJobDirection::from(job_type)
    }

    fn job_ending(result: JobResult) -> BootvineJobEnding {
        BootvineJobEnding::from(result)
    }
}

impl BootFeed for SystemdLink {
    type ManagerError = LinkError;

    fn manager_stage(&self, scope: Scope, request: RunRequest) -> SystemdManagerStage {
        match (request, scope) {
            (RunRequest::Shutdown, _) => SystemdManagerStage::Shutdown,
            (RunRequest::Boot, Scope::User) => SystemdManagerStage::UserManager,
            (RunRequest::Boot, Scope::System) if Path::new(INITRD_RELEASE).exists() => {
                SystemdManagerStage::Initrd
            }
            (RunRequest::Boot, Scope::System) => SystemdManagerStage::Userspace,
        }
    }

    async fn boot_progress(&self) -> Result<BootProgress, LinkError> {
        Ok(queried_boot_progress().await?)
    }

    fn boot_changes(
        &self,
        stage: SystemdManagerStage,
        scope: Scope,
        root: RootRequest,
        followed_units: Vec<BootvineUnitKey>,
    ) -> impl Stream<Item = Result<Vec<BootChange>, LinkError>> + use<> {
        boot_change_stream(stage, scope, root, followed_units)
    }
}

impl ConsoleInteraction for SystemdLink {
    fn password_requests(
        &self,
    ) -> impl Stream<Item = Result<Vec<PasswordRequest>, LinkError>> + use<> {
        password_request_stream().map(|listed| Ok(listed.map_err(LinkFailure::from)?))
    }

    fn password_abandoned(
        &self,
        deadline: PromptDeadline,
        asker: PromptAsker,
    ) -> impl Future<Output = Result<(), LinkError>> + use<> {
        until_abandoned(deadline, asker).map(|abandoned| Ok(abandoned.map_err(LinkFailure::from)?))
    }

    fn console_prompt(&self) -> Result<ConsolePrompt, LinkError> {
        Ok(console_prompt().map_err(LinkFailure::from)?)
    }

    fn console_prompts(&self) -> impl Stream<Item = Result<ConsolePrompt, LinkError>> + use<> {
        stream::pending()
    }

    fn answer_password(&self, answer: PasswordAnswer) -> impl Future<Output = io::Result<()>> {
        ready(send_answer(&answer))
    }

    async fn console_successor(&self) -> Result<ConsoleSuccessor, LinkError> {
        Ok(queried_console_successor().await?)
    }

    async fn display_manager(&self) -> Result<DisplayManager, LinkError> {
        Ok(queried_display_manager().await?)
    }

    async fn restore_status_output(&self) -> Result<(), LinkError> {
        Ok(change_status_output(StatusOutput::Configured).await?)
    }

    async fn silence_status_output(&self) -> Result<(), LinkError> {
        Ok(change_status_output(StatusOutput::Silent).await?)
    }

    async fn quiet_status_output_during<Outer: From<LinkError>>(
        &self,
        watch: impl Future<Output = Result<StatusRelease, Outer>>,
    ) -> Result<StatusRelease, Outer> {
        restore_status_after_watch(watch).await
    }
}

impl RunReplay for SystemdLink {
    type ReplayError = ReplayError;

    async fn replayed_run(
        &self,
        request: RunRequest,
        boots_back: usize,
    ) -> Result<ReplayedRun<Self>, ReplayError> {
        replayed_run(request, boots_back).await
    }
}

impl SystemInstall for SystemdLink {
    type InstallError = SystemdInstallError;

    type HealthFinding = SystemdHealthFinding;

    fn packaged_files(&self, prefix: &Path, binary_path: &str) -> Vec<PackagedFile> {
        systemd_install::packaged_files(prefix, binary_path)
    }

    fn packaged_directories(&self, prefix: &Path) -> Vec<PathBuf> {
        systemd_install::packaged_directories(prefix)
    }

    fn initramfs_support(&self) -> InitramfsSupport {
        InitramfsSupport::Supported
    }

    fn initramfs_hook_files(&self, generator: InitramfsGenerator) -> Vec<PackagedFile> {
        systemd_install::initramfs_hook_files(generator)
    }

    fn activate(&self) -> Result<(), SystemdInstallError> {
        systemd_install::activate()
    }

    fn deactivate(&self, prefix: &Path) -> Result<(), SystemdInstallError> {
        systemd_install::deactivate(prefix)
    }

    fn reload_units(&self) -> Result<(), SystemdInstallError> {
        systemd_install::reload_units()
    }

    fn preview_shutdown_on_console(&self) -> Result<(), SystemdInstallError> {
        systemd_install::preview_shutdown_on_console()
    }

    fn health_findings(
        &self,
        running_version: &'static str,
    ) -> Result<Vec<SystemdHealthFinding>, SystemdInstallError> {
        systemd_install::health_findings(running_version)
    }

    fn health_verdict(finding: &SystemdHealthFinding) -> HealthVerdict {
        finding.verdict()
    }
}
