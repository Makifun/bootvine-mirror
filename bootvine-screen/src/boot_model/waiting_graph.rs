use std::{cmp::Ordering, collections::HashMap, time::Duration};

use bootvine_service_manager::service_manager::ServiceManager;
use petgraph::graph::DiGraph;

use super::{
    BootTracker, BootvineJobDirection, BootvineJobEnding, TransitionTime, UnitRecord, UnitStatus,
};

pub(super) type WaitingGraph<'units, Manager> =
    DiGraph<&'units <Manager as ServiceManager>::UnitName, ()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SiblingRank {
    RunningSince(Duration),
    Failed,
    Waiting,
}

impl<Manager: ServiceManager> From<&UnitRecord<Manager>> for SiblingRank {
    fn from(record: &UnitRecord<Manager>) -> Self {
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

impl<Manager: ServiceManager> BootTracker<Manager> {
    pub(super) fn sibling_order(
        &self,
        left: &Manager::UnitName,
        right: &Manager::UnitName,
    ) -> Ordering {
        SiblingRank::from(&self.units[left])
            .cmp(&SiblingRank::from(&self.units[right]))
            .then_with(|| left.cmp(right))
    }

    pub(super) fn waiting_graph(&self, finished_since: Duration) -> WaitingGraph<'_, Manager> {
        let root_target = self.root.unit();
        let mut drawn_units: Vec<&Manager::UnitName> = self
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
        let mut graph = WaitingGraph::<Manager>::new();
        let mut node_of_unit = HashMap::new();
        drawn_units.iter().for_each(|unit| {
            node_of_unit.insert(*unit, graph.add_node(*unit));
        });
        drawn_units.iter().for_each(|waiter| {
            self.waited_dependencies(&self.units[*waiter])
                .filter_map(|dependency| node_of_unit.get(dependency))
                .for_each(|dependency_node| {
                    graph.update_edge(node_of_unit[waiter], *dependency_node, ());
                });
        });
        graph
    }

    fn waited_dependencies<'units>(
        &'units self,
        waiter: &'units UnitRecord<Manager>,
    ) -> impl Iterator<Item = &'units Manager::UnitName> {
        let started_after = match waiter.progress.direction() {
            BootvineJobDirection::Stop => [].as_slice(),
            BootvineJobDirection::Start | BootvineJobDirection::Unknown => {
                waiter.facts.after.as_slice()
            }
        };
        let stopped_before = waiter.facts.before.iter().filter(|dependency| {
            self.units
                .get(*dependency)
                .is_some_and(|record| record.progress.direction() == BootvineJobDirection::Stop)
        });
        started_after.iter().chain(stopped_before)
    }
}
