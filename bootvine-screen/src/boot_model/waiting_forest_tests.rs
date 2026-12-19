use std::{iter::once, time::Duration};

use super::{BootTracker, BootTreeNode, JobResult, Phase, StageProgress};
use crate::boot_test_fixtures::{queued_boot, waiting};

fn outline_lines(nodes: &[BootTreeNode], depth: usize) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| {
            let indent = "  ".repeat(depth);
            let label = &node.summary().display_label;
            let line = match node {
                BootTreeNode::Stage { stage_progress, .. } => {
                    format!("{indent}{label} {stage_progress:?}")
                }
                BootTreeNode::Unit { .. } => format!("{indent}{label}"),
            };
            once(line).chain(outline_lines(node.child_nodes(), depth + 1))
        })
        .collect()
}

fn outline(state: &BootTracker, finished_since: Duration) -> Vec<String> {
    outline_lines(&state.waiting_forest(finished_since), 0)
}

#[test]
fn a_chain_nests_each_unit_under_the_one_waiting_for_it() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service"]),
            waiting("app.service", &["db.service"]),
            waiting("db.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Current", "  app", "    db"]
    );
}

#[test]
fn a_shared_dependency_is_drawn_once_under_the_first_waiter() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["web.service", "api.service"]),
            waiting("web.service", &["db.service"]),
            waiting("api.service", &["db.service"]),
            waiting("db.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Current", "  api", "    db", "  web"]
    );
}

#[test]
fn a_direct_wait_that_is_also_indirect_nests_at_the_deepest_waiter() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service", "db.service"]),
            waiting("app.service", &["db.service"]),
            waiting("db.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Current", "  app", "    db"]
    );
}

#[test]
fn each_stage_draws_the_units_it_waits_for_first() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["basic.target", "app.service"]),
            waiting("basic.target", &["mount.service"]),
            waiting("app.service", &["mount.service"]),
            waiting("mount.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        [
            "basic.target Current",
            "  mount",
            "multi-user.target Upcoming",
            "  app",
        ]
    );
}

#[test]
fn a_reached_stage_with_nothing_left_is_left_out() {
    let mut state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["basic.target"]),
            waiting("sysinit.target", &[]),
            waiting("basic.target", &["sysinit.target", "app.service"]),
            waiting("app.service", &[]),
        ],
    );
    state.finish_job(2, JobResult::Done, Duration::from_secs(1));
    assert_eq!(
        outline(&state, Duration::from_secs(5)),
        [
            "basic.target Current",
            "  app",
            "multi-user.target Upcoming"
        ]
    );
}

#[test]
fn a_recently_finished_unit_stays_under_its_waiter_until_the_cutoff() {
    let mut state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service"]),
            waiting("app.service", &[]),
        ],
    );
    state.finish_job(2, JobResult::Done, Duration::from_secs(10));
    assert_eq!(
        outline(&state, Duration::from_secs(5)),
        ["multi-user.target Current", "  app"]
    );
    assert_eq!(
        outline(&state, Duration::from_secs(15)),
        ["multi-user.target Current"]
    );
}

#[test]
fn units_nobody_waits_for_are_drawn_after_the_stages() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service"]),
            waiting("app.service", &[]),
            waiting("stray.service", &["helper.service"]),
            waiting("helper.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Current", "  app", "stray", "  helper"]
    );
}

#[test]
fn a_user_session_only_draws_what_its_root_waits_for() {
    let state = queued_boot(
        Phase::User,
        Duration::ZERO,
        [
            waiting("default.target", &["app.service"]),
            waiting("app.service", &[]),
            waiting("stray.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["default.target Current", "  app"]
    );
}

#[test]
fn an_ordering_cycle_still_draws_every_unit_once() {
    let state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["left.service"]),
            waiting("left.service", &["right.service"]),
            waiting("right.service", &["left.service"]),
        ],
    );
    let lines = outline(&state, Duration::ZERO);
    let count = |label: &str| lines.iter().filter(|line| line.trim() == label).count();
    assert_eq!((count("left"), count("right")), (1, 1));
    assert_eq!(lines[0], "multi-user.target Current");
}

#[test]
fn stage_progress_marks_reached_current_and_upcoming() {
    let mut state = queued_boot(
        Phase::Host,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["basic.target"]),
            waiting("basic.target", &["sysinit.target"]),
            waiting("sysinit.target", &["early.service"]),
            waiting("early.service", &[]),
        ],
    );
    state.finish_job(4, JobResult::Done, Duration::from_secs(1));
    state.finish_job(3, JobResult::Done, Duration::from_secs(2));
    let stage_marks: Vec<StageProgress> = state
        .waiting_forest(Duration::ZERO)
        .iter()
        .filter_map(|node| match node {
            BootTreeNode::Stage { stage_progress, .. } => Some(*stage_progress),
            BootTreeNode::Unit { .. } => None,
        })
        .collect();
    assert_eq!(
        stage_marks,
        [
            StageProgress::Reached,
            StageProgress::Current,
            StageProgress::Upcoming
        ]
    );
}
