use std::{iter::once, time::Duration};

use super::{BootTracker, BootTreeNode};
use crate::{
    boot_model::BootvineJobEnding,
    boot_test_fixtures::{Phase, TestTimeline, queued_boot, waiting},
};

fn outline_lines(nodes: &[BootTreeNode], depth: usize) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| {
            let indent = "  ".repeat(depth);
            let label = &node.summary().display_label;
            let line = match node {
                BootTreeNode::RootTarget {
                    target_progress, ..
                } => {
                    format!("{indent}{label} {target_progress:?}")
                }
                BootTreeNode::Unit { .. } => format!("{indent}{label}"),
            };
            once(line).chain(outline_lines(node.child_nodes(), depth + 1))
        })
        .collect()
}

fn outline(state: &BootTracker<TestTimeline>, finished_since: Duration) -> Vec<String> {
    outline_lines(&state.waiting_forest(finished_since), 0)
}

#[test]
fn a_chain_nests_each_unit_under_the_one_waiting_for_it() {
    let state = queued_boot(
        Phase::StageTwoStartup,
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
        Phase::StageTwoStartup,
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
        Phase::StageTwoStartup,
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
fn other_targets_nest_as_ordinary_units_under_the_root_target() {
    let state = queued_boot(
        Phase::StageTwoStartup,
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
            "multi-user.target Current",
            "  app",
            "    mount",
            "  basic.target",
        ]
    );
}

#[test]
fn a_finished_target_below_the_root_is_dropped_after_the_cutoff() {
    let mut state = queued_boot(
        Phase::StageTwoStartup,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["basic.target"]),
            waiting("sysinit.target", &[]),
            waiting("basic.target", &["sysinit.target", "app.service"]),
            waiting("app.service", &[]),
        ],
    );
    state.finish_job(
        &String::from("sysinit.target"),
        BootvineJobEnding::Done,
        Duration::from_secs(1),
    );
    assert_eq!(
        outline(&state, Duration::from_secs(5)),
        ["multi-user.target Current", "  basic.target", "    app"]
    );
}

#[test]
fn a_recently_finished_unit_stays_under_its_waiter_until_the_cutoff() {
    let mut state = queued_boot(
        Phase::StageTwoStartup,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service"]),
            waiting("app.service", &[]),
        ],
    );
    state.finish_job(
        &String::from("app.service"),
        BootvineJobEnding::Done,
        Duration::from_secs(10),
    );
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
fn units_nobody_waits_for_are_drawn_after_the_root_target() {
    let state = queued_boot(
        Phase::StageTwoStartup,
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
        Phase::UserSessionStartup,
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
        Phase::StageTwoStartup,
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
fn the_root_target_is_marked_reached_once_its_job_finished() {
    let mut state = queued_boot(
        Phase::StageTwoStartup,
        Duration::ZERO,
        [
            waiting("multi-user.target", &["app.service"]),
            waiting("app.service", &[]),
        ],
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Current", "  app"]
    );
    state.finish_job(
        &String::from("app.service"),
        BootvineJobEnding::Done,
        Duration::from_secs(1),
    );
    state.finish_job(
        &String::from("multi-user.target"),
        BootvineJobEnding::Done,
        Duration::from_secs(2),
    );
    assert_eq!(
        outline(&state, Duration::ZERO),
        ["multi-user.target Reached", "  app"]
    );
}
