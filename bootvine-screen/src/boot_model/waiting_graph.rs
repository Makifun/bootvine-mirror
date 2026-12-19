use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    time::Duration,
};

use petgraph::graph::DiGraph;

use super::{
    BootTracker, Completion, JobKind, JobProgress, TransitionTime, UnitRecord, UnitStatus,
};

pub(super) type WaitingGraph<'units> = DiGraph<&'units str, ()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SiblingRank {
    RunningSince(Duration),
    Failed,
    Waiting,
}

impl From<&UnitRecord> for SiblingRank {
    fn from(record: &UnitRecord) -> Self {
        match UnitStatus::from(record) {
            UnitStatus::Running { since, .. } => Self::RunningSince(since),
            UnitStatus::Done(Completion::Succeeded { at }) => {
                Self::RunningSince(match record.activity.inactive_exit {
                    TransitionTime::At(started_at) => started_at,
                    TransitionTime::Unreported => at,
                })
            }
            UnitStatus::Failed(_) => Self::Failed,
            UnitStatus::Waiting
            | UnitStatus::Done(Completion::Abandoned | Completion::Untouched) => Self::Waiting,
        }
    }
}

impl JobProgress {
    fn job_kind(self) -> JobKind {
        match self {
            Self::Pending(job) => job.kind,
            Self::Finished { kind, .. } => kind,
            Self::Untouched => JobKind::Unknown,
        }
    }
}

impl BootTracker {
    pub(super) fn sibling_order(&self, left: &str, right: &str) -> Ordering {
        SiblingRank::from(&self.units[left])
            .cmp(&SiblingRank::from(&self.units[right]))
            .then_with(|| left.cmp(right))
    }

    pub(super) fn waiting_graph(&self, finished_since: Duration) -> WaitingGraph<'_> {
        let milestones: HashSet<&str> = self.milestone_targets.iter().map(String::as_str).collect();
        let mut drawn_units: Vec<&str> = self
            .units
            .iter()
            .filter(|(name, record)| match UnitStatus::from(*record) {
                UnitStatus::Waiting | UnitStatus::Running { .. } | UnitStatus::Failed(_) => true,
                UnitStatus::Done(Completion::Succeeded { at }) => {
                    at >= finished_since || milestones.contains(name.as_str())
                }
                UnitStatus::Done(Completion::Abandoned) => milestones.contains(name.as_str()),
                UnitStatus::Done(Completion::Untouched) => false,
            })
            .map(|(name, _)| name.as_str())
            .collect();
        drawn_units.sort_by(|left, right| self.sibling_order(left, right));
        let mut graph = WaitingGraph::new();
        let mut node_of_unit = HashMap::new();
        drawn_units.iter().for_each(|unit| {
            node_of_unit.insert(*unit, graph.add_node(*unit));
        });
        drawn_units.iter().for_each(|waiter| {
            self.waited_dependencies(&self.units[*waiter])
                .filter(|dependency| !milestones.contains(dependency))
                .filter_map(|dependency| node_of_unit.get(dependency))
                .for_each(|dependency_node| {
                    graph.update_edge(node_of_unit[waiter], *dependency_node, ());
                });
        });
        graph
    }

    fn waited_dependencies<'units>(
        &'units self,
        waiter: &'units UnitRecord,
    ) -> impl Iterator<Item = &'units str> {
        let started_after = match waiter.progress.job_kind() {
            JobKind::TakesDown => [].as_slice(),
            JobKind::BringsUp | JobKind::Unknown => waiter.facts.after.as_slice(),
        };
        let stopped_before = waiter.facts.before.iter().filter(|dependency| {
            self.units
                .get(dependency.as_str())
                .is_some_and(|record| record.progress.job_kind() == JobKind::TakesDown)
        });
        started_after
            .iter()
            .chain(stopped_before)
            .map(String::as_str)
    }
}
