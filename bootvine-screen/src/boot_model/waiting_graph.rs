use std::{cmp::Ordering, collections::HashMap, time::Duration};

use bootvine_service_manager::boot_timeline::{BootTimeline, UnitNameOf};
use petgraph::graph::DiGraph;

use super::{BootTracker, BootvineJobEnding, TransitionTime, UnitRecord, UnitStatus};

pub(super) type WaitingGraph<'units, Timeline> = DiGraph<&'units UnitNameOf<Timeline>, ()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SiblingRank {
    RunningSince(Duration),
    Failed,
    Waiting,
}

impl<Timeline: BootTimeline> From<&UnitRecord<Timeline>> for SiblingRank {
    fn from(record: &UnitRecord<Timeline>) -> Self {
        match UnitStatus::from(record) {
            UnitStatus::Running { since, .. } => Self::RunningSince(since),
            UnitStatus::Finished {
                ending: BootvineJobEnding::Done,
                at,
            } => Self::RunningSince(match record.activity.inactive_exit {
                TransitionTime::At(started_at) => started_at,
                TransitionTime::Unreported => at,
            }),
            UnitStatus::Failed(_) => Self::Failed,
            UnitStatus::Waiting | UnitStatus::Finished { .. } | UnitStatus::NoJob => Self::Waiting,
        }
    }
}

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    pub(super) fn sibling_order(
        &self,
        left: &UnitNameOf<Timeline>,
        right: &UnitNameOf<Timeline>,
    ) -> Ordering {
        SiblingRank::from(&self.units[left])
            .cmp(&SiblingRank::from(&self.units[right]))
            .then_with(|| left.cmp(right))
    }

    pub(super) fn waiting_graph(&self, finished_since: Duration) -> WaitingGraph<'_, Timeline> {
        let root_target = self.root.unit();
        let mut drawn_units: Vec<&UnitNameOf<Timeline>> = self
            .units
            .iter()
            .filter(|(name, record)| match UnitStatus::from(*record) {
                UnitStatus::Waiting | UnitStatus::Running { .. } | UnitStatus::Failed(_) => true,
                UnitStatus::Finished {
                    ending: BootvineJobEnding::Done,
                    at,
                } => at >= finished_since || root_target == Some(*name),
                UnitStatus::Finished { .. } => root_target == Some(*name),
                UnitStatus::NoJob => false,
            })
            .map(|(name, _)| name)
            .collect();
        drawn_units.sort_by(|left, right| self.sibling_order(left, right));
        let mut graph = WaitingGraph::<Timeline>::new();
        let mut node_of_unit = HashMap::new();
        drawn_units.iter().for_each(|unit| {
            node_of_unit.insert(*unit, graph.add_node(*unit));
        });
        drawn_units.iter().for_each(|waiter| {
            self.units[*waiter]
                .waits_for
                .iter()
                .filter_map(|dependency| node_of_unit.get(dependency))
                .for_each(|dependency_node| {
                    graph.update_edge(node_of_unit[waiter], *dependency_node, ());
                });
        });
        graph
    }
}
