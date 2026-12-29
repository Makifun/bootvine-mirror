use std::time::Duration;

use super::{Activity, BootTracker, BootTreeNode, Phase, UnitFacts};
use crate::{
    boot_model::{
        BootvineJobDirection, BootvineJobEnding, BootvineUnitProgress, JobFailure, UnitStateReport,
    },
    boot_test_fixtures::{TestManager, facts, finish_numbered_job, test_vocabulary},
    phases::maintenance_shell::ShellJob,
};

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn track_and_queue(
    state: &mut BootTracker<TestManager>,
    id: u32,
    unit_facts: UnitFacts<TestManager>,
    kind: BootvineJobDirection,
) {
    let name = unit_facts.name.clone();
    state.track_unit(unit_facts, Activity::default());
    state.queue_job(id, &name, kind, Duration::ZERO);
}

fn stopping_facts(name: &str, after: &[&str], before: &[&str]) -> UnitFacts<TestManager> {
    UnitFacts {
        before: before.iter().copied().map(String::from).collect(),
        ..facts(name, after)
    }
}

fn labels(nodes: &[BootTreeNode]) -> Vec<&str> {
    nodes
        .iter()
        .map(|node| node.summary().display_label.as_str())
        .collect()
}

#[test]
fn a_failed_initrd_unit_is_not_counted_as_done_after_switching_root() {
    let mut state = BootTracker::new(Phase::InitrdStartup, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("cryptsetup.service", &[]),
        BootvineJobDirection::Start,
    );
    track_and_queue(
        &mut state,
        2,
        facts("udev.service", &[]),
        BootvineJobDirection::Start,
    );
    finish_numbered_job(
        &mut state,
        1,
        BootvineJobEnding::Failed(JobFailure::Failed),
        seconds(1),
    );
    finish_numbered_job(&mut state, 2, BootvineJobEnding::Done, seconds(2));
    state.switch_root(seconds(3));
    let initrd_phase = &state.finished_phases[0];
    assert_eq!(
        (initrd_phase.finished_units, initrd_phase.failed_units),
        (1, 1)
    );
    let tally = state.tally();
    assert_eq!((tally.done, tally.failed), (1, 1));
}

#[test]
fn an_initrd_unit_that_only_entered_the_failed_state_counts_as_failed() {
    let mut state = BootTracker::new(Phase::InitrdStartup, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("cryptsetup.service", &[]),
        BootvineJobDirection::Start,
    );
    state.update_activity(
        &String::from("cryptsetup.service"),
        Activity {
            state: UnitStateReport::Reported(BootvineUnitProgress::Failed),
            ..Activity::default()
        },
    );
    state.switch_root(seconds(3));
    assert_eq!(state.finished_phases[0].failed_units, 1);
}

#[test]
fn a_replaced_job_neither_fails_the_unit_nor_keeps_the_shell_queued() {
    let mut state = BootTracker::new(Phase::StageTwoStartup, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("emergency.service", &[]),
        BootvineJobDirection::Start,
    );
    state.queue_job(
        2,
        &String::from("emergency.service"),
        BootvineJobDirection::Stop,
        seconds(1),
    );
    finish_numbered_job(
        &mut state,
        1,
        BootvineJobEnding::Failed(JobFailure::Failed),
        seconds(2),
    );
    assert!(state.failed.is_empty());
    finish_numbered_job(&mut state, 2, BootvineJobEnding::Done, seconds(3));
    assert_eq!(state.shell_job(), ShellJob::NotQueued);
}

#[test]
fn a_finished_stop_job_keeps_its_place_in_the_shutdown_tree() {
    let mut state = BootTracker::new(Phase::SystemShutdown, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        stopping_facts("app.service", &[], &["network.service"]),
        BootvineJobDirection::Stop,
    );
    track_and_queue(
        &mut state,
        2,
        stopping_facts("network.service", &["app.service"], &[]),
        BootvineJobDirection::Stop,
    );
    finish_numbered_job(&mut state, 2, BootvineJobEnding::Done, seconds(1));
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["app"]);
    assert_eq!(labels(forest[0].child_nodes()), ["network"]);
}

#[test]
fn a_sibling_reaching_a_unit_only_through_its_ancestor_does_not_hide_it() {
    let mut state = BootTracker::new(Phase::UserSessionStartup, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("default.target", &["app.service", "sync.service"]),
        BootvineJobDirection::Start,
    );
    track_and_queue(
        &mut state,
        2,
        facts("app.service", &["default.target"]),
        BootvineJobDirection::Start,
    );
    track_and_queue(
        &mut state,
        3,
        facts("sync.service", &[]),
        BootvineJobDirection::Start,
    );
    state.set_root(String::from("default.target"));
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["default.target"]);
    assert_eq!(labels(forest[0].child_nodes()), ["app", "sync"]);
}

#[test]
fn a_unit_tracked_in_the_failed_state_is_recorded_as_failed() {
    let mut state = BootTracker::new(Phase::InitrdStartup, &test_vocabulary());
    state.track_unit(
        facts("cryptsetup.service", &[]),
        Activity {
            state: UnitStateReport::Reported(BootvineUnitProgress::Failed),
            ..Activity::default()
        },
    );
    state.queue_job(
        1,
        &String::from("cryptsetup.service"),
        BootvineJobDirection::Start,
        Duration::ZERO,
    );
    let tally = state.tally();
    assert_eq!((tally.waiting, tally.failed), (0, 1));
    assert_eq!(state.failed.len(), 1);
    assert_eq!(state.failed[0].unit, String::from("cryptsetup.service"));
    state.switch_root(seconds(3));
    assert_eq!(state.finished_phases[0].failed_units, 1);
}
