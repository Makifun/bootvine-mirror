use std::time::Duration;

use super::{
    ActiveState, Activity, BootTracker, BootTreeNode, JobResult, JobType, Phase, ShellJob,
    UnitFacts,
};
use crate::boot_test_fixtures::{facts, test_vocabulary};

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn track_and_queue(state: &mut BootTracker, id: u32, unit_facts: UnitFacts, kind: JobType) {
    let name = unit_facts.name.clone();
    state.track_unit(unit_facts, Activity::default());
    state.queue_job(id, &name, kind, Duration::ZERO);
}

fn stopping_facts(name: &str, after: &[&str], before: &[&str]) -> UnitFacts {
    UnitFacts {
        before: before.iter().map(ToString::to_string).collect(),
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
    let mut state = BootTracker::new(Phase::Initrd, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("cryptsetup.service", &[]),
        JobType::Start,
    );
    track_and_queue(&mut state, 2, facts("udev.service", &[]), JobType::Start);
    state.finish_job(1, JobResult::Failed, seconds(1));
    state.finish_job(2, JobResult::Done, seconds(2));
    state.switch_root(seconds(3));
    let initrd_stage = &state.finished_stages[0];
    assert_eq!(
        (initrd_stage.finished_units, initrd_stage.failed_units),
        (1, 1)
    );
    let tally = state.tally();
    assert_eq!((tally.done, tally.failed), (1, 1));
}

#[test]
fn an_initrd_unit_that_only_entered_the_failed_state_counts_as_failed() {
    let mut state = BootTracker::new(Phase::Initrd, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("cryptsetup.service", &[]),
        JobType::Start,
    );
    state.update_activity(
        "cryptsetup.service",
        Activity {
            state: ActiveState::Failed,
            ..Activity::default()
        },
    );
    state.switch_root(seconds(3));
    assert_eq!(state.finished_stages[0].failed_units, 1);
}

#[test]
fn a_replaced_job_neither_fails_the_unit_nor_keeps_the_shell_queued() {
    let mut state = BootTracker::new(Phase::Host, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("emergency.service", &[]),
        JobType::Start,
    );
    state.queue_job(2, "emergency.service", JobType::Stop, seconds(1));
    state.finish_job(1, JobResult::Failed, seconds(2));
    assert!(state.failed.is_empty());
    state.finish_job(2, JobResult::Done, seconds(3));
    assert_eq!(state.shell_job(), ShellJob::NotQueued);
}

#[test]
fn a_finished_stop_job_keeps_its_place_in_the_shutdown_tree() {
    let mut state = BootTracker::new(Phase::Shutdown, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        stopping_facts("app.service", &[], &["network.service"]),
        JobType::Stop,
    );
    track_and_queue(
        &mut state,
        2,
        stopping_facts("network.service", &["app.service"], &[]),
        JobType::Stop,
    );
    state.finish_job(2, JobResult::Done, seconds(1));
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["app"]);
    assert_eq!(labels(forest[0].child_nodes()), ["network"]);
}

#[test]
fn a_milestone_reached_out_of_order_does_not_move_the_next_start_back() {
    let mut state = BootTracker::new(Phase::Host, &test_vocabulary());
    track_and_queue(&mut state, 1, facts("sysinit.target", &[]), JobType::Start);
    track_and_queue(&mut state, 2, facts("basic.target", &[]), JobType::Start);
    track_and_queue(
        &mut state,
        3,
        facts("multi-user.target", &[]),
        JobType::Start,
    );
    state.finish_job(1, JobResult::Done, seconds(10));
    state.finish_job(2, JobResult::Done, seconds(5));
    state.finish_job(3, JobResult::Done, seconds(20));
    let multi_user_row = state
        .milestones()
        .into_iter()
        .find(|row| row.label == "multi-user.target")
        .expect("multi-user.target was reached");
    assert_eq!(multi_user_row.started_at, seconds(10));
}

#[test]
fn a_sibling_reaching_a_unit_only_through_its_ancestor_does_not_hide_it() {
    let mut state = BootTracker::new(Phase::User, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("default.target", &["app.service", "sync.service"]),
        JobType::Start,
    );
    track_and_queue(
        &mut state,
        2,
        facts("app.service", &["default.target"]),
        JobType::Start,
    );
    track_and_queue(&mut state, 3, facts("sync.service", &[]), JobType::Start);
    state.set_root("default.target".to_owned());
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(&forest), ["default.target"]);
    assert_eq!(labels(forest[0].child_nodes()), ["app", "sync"]);
}

#[test]
fn a_sibling_reaching_a_unit_only_through_a_later_milestone_does_not_hide_it() {
    let mut state = BootTracker::new(Phase::Host, &test_vocabulary());
    track_and_queue(
        &mut state,
        1,
        facts("basic.target", &["app.service", "sync.service"]),
        JobType::Start,
    );
    track_and_queue(
        &mut state,
        2,
        facts("app.service", &["multi-user.target"]),
        JobType::Start,
    );
    track_and_queue(
        &mut state,
        3,
        facts("multi-user.target", &["sync.service"]),
        JobType::Start,
    );
    track_and_queue(&mut state, 4, facts("sync.service", &[]), JobType::Start);
    let forest = state.waiting_forest(Duration::ZERO);
    assert_eq!(labels(forest[0].child_nodes()), ["app", "sync"]);
}
