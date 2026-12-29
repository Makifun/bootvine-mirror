use std::{
    future::{Future, pending},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use bootvine_service_manager::{
    console_session_error::ConsoleSessionError,
    init_system_install::{HealthVerdict, InitramfsGenerator, InitramfsSupport, PackagedFile},
    install_error::InstallError,
    password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
    service_manager::ServiceManager,
};
use futures::{Stream, stream};

use crate::{
    boot_model::{
        Activity, BootChange, BootProgress, BootTracker, BootvineJobDirection, BootvineJobEnding,
        BootvineKindTag, BootvineLabelSource, BootvineUnitDrawing, BootvineUnitProgress,
        BootvineUnitRole, ConsolePrompt, JobProgress, ManagerVocabulary, Phase, RootRequest,
        RunRequest, Scope, TransitionTime, UnitDescription, UnitFacts, UnitStateReport,
        UnitTimeouts,
    },
    phases::{
        console_handover::DisplayManager, kernel_module_loading::ModuleLoading,
        viewer_succession::ConsoleSuccessor,
    },
    screen_components::watch_progress::StatusRelease,
    screen_glyphs::nerd_icons::{SERVICE_ICON, TARGET_ICON},
};

#[derive(Clone)]
pub(crate) struct TestManager;

impl ServiceManager for TestManager {
    type ManagerError = ConsoleSessionError;
    type InstallError = InstallError;
    type HealthFinding = String;
    type UnitName = String;
    type UnitState = BootvineUnitProgress;
    type JobId = u32;
    type JobType = BootvineJobDirection;
    type JobResult = BootvineJobEnding;
    type FailureReason = String;

    fn named_unit(written_name: &str) -> String {
        written_name.to_owned()
    }

    fn unit_label(unit: &String) -> String {
        match unit.rsplit_once('.') {
            Some((prefix, "service" | "device" | "mount")) => prefix.to_owned(),
            Some(_) | None => unit.clone(),
        }
    }

    fn unit_drawing(unit: &String) -> BootvineUnitDrawing {
        match unit.rsplit_once('.') {
            Some((_, "target")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Milestone,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Target",
                    nerd_icon: TARGET_ICON,
                },
            },
            Some((_, "service")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Tagged {
                    word: "Service",
                    nerd_icon: SERVICE_ICON,
                },
            },
            Some((_, "device" | "mount")) => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Description,
                kind_tag: BootvineKindTag::Untagged,
            },
            Some(_) | None => BootvineUnitDrawing {
                role: BootvineUnitRole::Work,
                label_source: BootvineLabelSource::Name,
                kind_tag: BootvineKindTag::Untagged,
            },
        }
    }

    fn unit_progress(state: BootvineUnitProgress) -> BootvineUnitProgress {
        state
    }

    fn job_direction(job_type: BootvineJobDirection) -> BootvineJobDirection {
        job_type
    }

    fn job_ending(result: BootvineJobEnding) -> BootvineJobEnding {
        result
    }

    fn packaged_files(&self, _prefix: &Path, _binary_path: &str) -> Vec<PackagedFile> {
        Vec::new()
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

    fn activate(&self) -> Result<(), InstallError> {
        Ok(())
    }

    fn deactivate(&self, _prefix: &Path) -> Result<(), InstallError> {
        Ok(())
    }

    fn reload_units(&self) -> Result<(), InstallError> {
        Ok(())
    }

    fn health_findings(&self, _running_version: &'static str) -> Result<Vec<String>, InstallError> {
        Ok(Vec::new())
    }

    fn health_verdict(_finding: &String) -> HealthVerdict {
        HealthVerdict::Healthy
    }

    fn vocabulary(&self) -> ManagerVocabulary<Self> {
        test_vocabulary()
    }

    fn starting_phase(&self, _scope: Scope, _request: RunRequest) -> Phase {
        Phase::StageTwoStartup
    }

    fn boot_progress(&self) -> impl Future<Output = Result<BootProgress, ConsoleSessionError>> {
        pending()
    }

    fn boot_changes(
        &self,
        _phase: Phase,
        _scope: Scope,
        _root: RootRequest<Self>,
    ) -> impl Stream<Item = Result<Vec<BootChange<Self>>, ConsoleSessionError>> + use<> {
        stream::pending()
    }

    fn password_requests(
        &self,
    ) -> impl Stream<Item = Result<Vec<PasswordRequest>, ConsoleSessionError>> + use<> {
        stream::pending()
    }

    fn password_abandoned(
        &self,
        _deadline: PromptDeadline,
        _asker: PromptAsker,
    ) -> impl Future<Output = Result<(), ConsoleSessionError>> + use<> {
        pending()
    }

    fn console_prompt(&self) -> Result<ConsolePrompt, ConsoleSessionError> {
        Ok(ConsolePrompt::Absent)
    }

    fn console_prompts(
        &self,
    ) -> impl Stream<Item = Result<ConsolePrompt, ConsoleSessionError>> + use<> {
        stream::pending()
    }

    fn answer_password(&self, _answer: PasswordAnswer) -> impl Future<Output = io::Result<()>> {
        pending()
    }

    fn console_successor(
        &self,
    ) -> impl Future<Output = Result<ConsoleSuccessor, ConsoleSessionError>> {
        pending()
    }

    fn display_manager(&self) -> impl Future<Output = Result<DisplayManager, ConsoleSessionError>> {
        pending()
    }

    fn restore_status_output(&self) -> impl Future<Output = Result<(), ConsoleSessionError>> {
        pending()
    }

    fn silence_status_output(&self) -> impl Future<Output = Result<(), ConsoleSessionError>> {
        pending()
    }

    fn quiet_status_output_during<Outer: From<ConsoleSessionError>>(
        &self,
        _watch: impl Future<Output = Result<StatusRelease, Outer>>,
    ) -> impl Future<Output = Result<(), Outer>> {
        pending()
    }
}

pub(crate) struct QueuedUnit {
    pub facts: UnitFacts<TestManager>,
    pub waits_for: Vec<String>,
    pub activity: Activity<TestManager>,
    pub kind: BootvineJobDirection,
}

pub(crate) fn facts(name: &str) -> UnitFacts<TestManager> {
    UnitFacts {
        name: name.to_owned(),
        description: UnitDescription::Missing,
        timeouts: UnitTimeouts::default(),
    }
}

pub(crate) fn activating(since: Duration) -> Activity<TestManager> {
    Activity {
        state: UnitStateReport::Reported(BootvineUnitProgress::Starting),
        inactive_exit: TransitionTime::At(since),
        ..Activity::default()
    }
}

pub(crate) fn waiting(name: &str, after: &[&str]) -> QueuedUnit {
    QueuedUnit {
        facts: facts(name),
        waits_for: after.iter().copied().map(String::from).collect(),
        activity: Activity::default(),
        kind: BootvineJobDirection::Start,
    }
}

pub(crate) fn running(name: &str, after: &[&str], since: Duration) -> QueuedUnit {
    QueuedUnit {
        activity: activating(since),
        ..waiting(name, after)
    }
}

pub(crate) const HANDOFF_UNIT: &str = "display-manager.service";

pub(crate) fn test_vocabulary() -> ManagerVocabulary<TestManager> {
    ManagerVocabulary {
        module_loading: ModuleLoading::ByUnit(String::from("systemd-modules-load.service")),
        handoff_unit: String::from(HANDOFF_UNIT),
        shell_units: ["emergency.service", "rescue.service"]
            .map(String::from)
            .to_vec(),
        shutdown_successor: "systemd-shutdown".to_owned(),
    }
}

pub(crate) fn queued_boot(
    phase: Phase,
    queued_at: Duration,
    units: impl IntoIterator<Item = QueuedUnit>,
) -> BootTracker<TestManager> {
    let mut state = BootTracker::new(phase, &test_vocabulary());
    units.into_iter().zip(1..).for_each(|(unit, id)| {
        if id == 1 {
            state.set_root(unit.facts.name.clone());
        }
        queue_unit(&mut state, id, unit, queued_at);
    });
    state
}

pub(crate) fn queue_unit(
    state: &mut BootTracker<TestManager>,
    id: u32,
    unit: QueuedUnit,
    queued_at: Duration,
) {
    let name = unit.facts.name.clone();
    state.track_unit(unit.facts, unit.activity);
    state.queue_job(id, &name, unit.kind, queued_at);
    state.order_job(&name, unit.waits_for);
}

pub(crate) fn finish_numbered_job(
    state: &mut BootTracker<TestManager>,
    id: u32,
    result: BootvineJobEnding,
    at: Duration,
) {
    let unit = state
        .units
        .iter()
        .find(|(_, record)| {
            matches!(record.progress, JobProgress::Pending(pending_job) if pending_job.id == id)
        })
        .map(|(unit, _)| unit.clone());
    match unit {
        Some(unit) => state.finish_job(&unit, id, result, at),
        None => state.latest_report = state.latest_report.max(at),
    }
}
