use std::{fmt::Display, time::Duration};

use bootvine_service_manager::service_manager::UnitVocabulary;

use crate::{
    boot_model::{
        Activity, BootTracker, BootvineJobDirection, BootvineJobEnding, BootvineKindTag,
        BootvineLabelSource, BootvineUnitDrawing, BootvineUnitProgress, BootvineUnitRole,
        JobProgress, ManagerVocabulary, Phase, TransitionTime, UnitDescription, UnitFacts,
        UnitStateReport, UnitTimeouts,
    },
    phases::kernel_module_loading::ModuleLoading,
    screen_glyphs::nerd_icons::{SERVICE_ICON, TARGET_ICON},
};

#[derive(Clone)]
pub(crate) struct TestManager;

impl UnitVocabulary for TestManager {
    type UnitName = String;

    type UnitState = BootvineUnitProgress;

    type JobId = u32;

    type JobType = BootvineJobDirection;

    type JobResult = BootvineJobEnding;

    type FailureReason = String;

    fn named_unit(written_name: &str) -> String {
        written_name.to_owned()
    }

    fn unit_label(unit: &String) -> impl Display {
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
