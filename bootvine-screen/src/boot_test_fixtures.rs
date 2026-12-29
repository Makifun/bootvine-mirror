use std::time::Duration;

use crate::{
    boot_model::{
        ActiveState, Activity, BootTracker, JobType, ManagerVocabulary, Phase, TransitionTime,
        UnitDescription, UnitFacts, UnitName, UnitTimeouts,
    },
    phases::kernel_module_loading::ModuleLoading,
};

pub(crate) struct QueuedUnit {
    pub facts: UnitFacts,
    pub activity: Activity,
    pub kind: JobType,
}

pub(crate) fn facts(name: &str, after: &[&str]) -> UnitFacts {
    let name = UnitName::from(name);
    UnitFacts {
        kind: name.kind(),
        name,
        description: UnitDescription::Missing,
        after: after.iter().copied().map(UnitName::from).collect(),
        before: Vec::new(),
        timeouts: UnitTimeouts::default(),
    }
}

pub(crate) fn activating(since: Duration) -> Activity {
    Activity {
        state: ActiveState::Activating,
        inactive_exit: TransitionTime::At(since),
        ..Activity::default()
    }
}

pub(crate) fn waiting(name: &str, after: &[&str]) -> QueuedUnit {
    QueuedUnit {
        facts: facts(name, after),
        activity: Activity::default(),
        kind: JobType::Start,
    }
}

pub(crate) fn running(name: &str, after: &[&str], since: Duration) -> QueuedUnit {
    QueuedUnit {
        activity: activating(since),
        ..waiting(name, after)
    }
}

pub(crate) const HANDOFF_UNIT: &str = "display-manager.service";

pub(crate) fn test_vocabulary() -> ManagerVocabulary {
    ManagerVocabulary {
        module_loading: ModuleLoading::ByUnit(UnitName::from("systemd-modules-load.service")),
        handoff_unit: UnitName::from(HANDOFF_UNIT),
        shell_units: ["emergency.service", "rescue.service"]
            .map(UnitName::from)
            .to_vec(),
        shutdown_successor: "systemd-shutdown".to_owned(),
    }
}

pub(crate) fn queued_boot(
    phase: Phase,
    queued_at: Duration,
    units: impl IntoIterator<Item = QueuedUnit>,
) -> BootTracker {
    let mut state = BootTracker::new(phase, &test_vocabulary());
    units.into_iter().zip(1..).for_each(|(unit, id)| {
        if id == 1 {
            state.set_root(unit.facts.name.clone());
        }
        queue_unit(&mut state, id, unit, queued_at);
    });
    state
}

pub(crate) fn queue_unit(state: &mut BootTracker, id: u32, unit: QueuedUnit, queued_at: Duration) {
    let name = unit.facts.name.clone();
    state.track_unit(unit.facts, unit.activity);
    state.queue_job(id, &name, unit.kind, queued_at);
}
