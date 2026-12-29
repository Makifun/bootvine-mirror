use std::time::Duration;

use super::{Activity, BootTracker, BootTreeNode, UnitFacts};
use crate::{
    boot_model::{
        BootvineJobDirection, BootvineJobEnding, BootvineUnitProgress, JobFailure, UnitStateReport,
    },
    boot_test_fixtures::{Phase, TestManager, TestMilestone, TestTimeline, facts},
    phases::maintenance_shell::ShellJob,
};

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn track_and_queue(
    state: &mut BootTracker<TestTimeline>,
    unit_facts: UnitFacts<TestManager>,
    kind: BootvineJobDirection,
) {
    let name = unit_facts.name.clone();
    state.track_unit(unit_facts, Activity::default());
    state.queue_job(&name, kind, Duration::ZERO);
}

fn labels(nodes: &[BootTreeNode]) -> Vec<&str> {
    nodes
        .iter()
        .map(|node| node.summary().display_label.as_str())
        .collect()
}

#[test]
fn a_failed_initrd_unit_is_not_counted_as_done_after_switching_root() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::InitrdStartup);
    track_and_queue(
        &mut state,
        facts("cryptsetup.service"),
        BootvineJobDirection::Start,
    );
    track_and_queue(
        &mut state,
        facts("udev.service"),
        BootvineJobDirection::Start,
    );
    state.finish_job(
        &String::from("cryptsetup.service"),
        BootvineJobEnding::Failed(JobFailure::Failed),
        seconds(1),
    );
    state.finish_job(
        &String::from("udev.service"),
        BootvineJobEnding::Done,
        seconds(2),
    );
    state.reach_milestone(TestMilestone::SwitchRootStarted, seconds(3));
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
    let mut state = BootTracker::<TestTimeline>::new(Phase::InitrdStartup);
    track_and_queue(
        &mut state,
        facts("cryptsetup.service"),
        BootvineJobDirection::Start,
    );
    state.update_activity(
        &String::from("cryptsetup.service"),
        Activity {
            state: UnitStateReport::Reported(BootvineUnitProgress::Failed),
            ..Activity::default()
        },
    );
    state.reach_milestone(TestMilestone::SwitchRootStarted, seconds(3));
    assert_eq!(state.finished_phases[0].failed_units, 1);
}

#[test]
fn a_replacing_job_takes_the_place_of_the_job_it_replaces() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::StageTwoStartup);
    track_and_queue(
        &mut state,
        facts("emergency.service"),
        BootvineJobDirection::Start,
    );
    state.queue_job(
        &String::from("emergency.service"),
        BootvineJobDirection::Stop,
        seconds(1),
    );
    state.finish_job(
        &String::from("emergency.service"),
        BootvineJobEnding::Done,
        seconds(3),
    );
    assert!(state.failed.is_empty());
    assert_eq!(state.shell_job(), ShellJob::NotQueued);
}

#[test]
fn a_finished_stop_job_keeps_its_place_in_the_shutdown_tree() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::SystemShutdown);
    track_and_queue(&mut state, facts("app.service"), BootvineJobDirection::Stop);
    state.order_job(
        &String::from("app.service"),
        [String::from("network.service")],
    );
    track_and_queue(
        &mut state,
        facts("network.service"),
        BootvineJobDirection::Stop,
    );
    state.finish_job(
        &String::from("network.service"),
        BootvineJobEnding::Done,
        seconds(1),
    );
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["app"]);
    assert_eq!(labels(forest[0].child_nodes()), ["network"]);
}

#[test]
fn a_sibling_reaching_a_unit_only_through_its_ancestor_does_not_hide_it() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::UserSessionStartup);
    track_and_queue(
        &mut state,
        facts("default.target"),
        BootvineJobDirection::Start,
    );
    state.order_job(
        &String::from("default.target"),
        ["app.service", "sync.service"].map(String::from),
    );
    track_and_queue(
        &mut state,
        facts("app.service"),
        BootvineJobDirection::Start,
    );
    state.order_job(
        &String::from("app.service"),
        [String::from("default.target")],
    );
    track_and_queue(
        &mut state,
        facts("sync.service"),
        BootvineJobDirection::Start,
    );
    state.set_root(String::from("default.target"));
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["default.target"]);
    assert_eq!(labels(forest[0].child_nodes()), ["app", "sync"]);
}

#[test]
fn a_unit_tracked_in_the_failed_state_is_recorded_as_failed() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::InitrdStartup);
    state.track_unit(
        facts("cryptsetup.service"),
        Activity {
            state: UnitStateReport::Reported(BootvineUnitProgress::Failed),
            ..Activity::default()
        },
    );
    state.queue_job(
        &String::from("cryptsetup.service"),
        BootvineJobDirection::Start,
        Duration::ZERO,
    );
    let tally = state.tally();
    assert_eq!((tally.waiting, tally.failed), (0, 1));
    assert_eq!(state.failed.len(), 1);
    assert_eq!(state.failed[0].unit, String::from("cryptsetup.service"));
    state.reach_milestone(TestMilestone::SwitchRootStarted, seconds(3));
    assert_eq!(state.finished_phases[0].failed_units, 1);
}
