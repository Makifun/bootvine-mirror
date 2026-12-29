use std::{
    collections::{HashMap, HashSet},
    iter::from_fn,
    time::Duration,
};

use bootvine_service_manager::{
    boot_timeline::{BootTimeline, UnitNameOf},
    service_manager::UnitVocabulary,
};
use petgraph::{
    Direction::Incoming,
    algo::{
        feedback_arc_set::greedy_feedback_arc_set,
        toposort,
        tred::{dag_to_toposorted_adjacency_list, dag_transitive_reduction_closure},
    },
    graph::{IndexType, NodeIndex},
    graphmap::DiGraphMap,
    visit::{DfsEvent, EdgeRef, IntoEdgeReferences, depth_first_search},
};

use super::{
    BootTracker, BootvinePhase, BootvineUnitDrawing, BootvineUnitRole, BootvineUnitStatus,
    BootvineUnwaitedUnits, UnitDescription, UnitRecord,
    unit_facts::{display_label, shown_description},
    waiting_graph::WaitingGraph,
};

type NestingGraph<'units, Timeline> = DiGraphMap<&'units UnitNameOf<Timeline>, ()>;

struct NestingEdge {
    waiter: NodeIndex,
    dependency: NodeIndex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitSummary {
    pub display_label: String,
    pub state_words: String,
    pub unit_description: UnitDescription,
    pub drawing: BootvineUnitDrawing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootTargetProgress {
    Reached,
    Current,
}

#[derive(Clone, Debug)]
pub enum BootTreeNode {
    RootTarget {
        target: UnitSummary,
        target_progress: RootTargetProgress,
        child_nodes: Vec<BootTreeNode>,
    },
    Unit {
        unit: UnitSummary,
        unit_status: BootvineUnitStatus,
        folded_chain: Vec<String>,
        child_nodes: Vec<BootTreeNode>,
    },
}

#[derive(Clone, Debug)]
pub struct FinishedPhaseTree<Phase> {
    pub phase: BootvinePhase<Phase>,
    pub tree_nodes: Vec<BootTreeNode>,
}

impl BootTreeNode {
    pub(crate) fn settled_nodes(self) -> Vec<Self> {
        match self {
            Self::RootTarget {
                target,
                target_progress: RootTargetProgress::Reached,
                child_nodes,
            } => vec![Self::RootTarget {
                target,
                target_progress: RootTargetProgress::Reached,
                child_nodes: settled_forest(child_nodes),
            }],
            Self::Unit {
                unit,
                unit_status:
                    unit_status @ (BootvineUnitStatus::Finished { .. } | BootvineUnitStatus::Failed(_)),
                folded_chain,
                child_nodes,
            } => vec![Self::Unit {
                unit,
                unit_status,
                folded_chain,
                child_nodes: settled_forest(child_nodes),
            }],
            Self::RootTarget {
                target_progress: RootTargetProgress::Current,
                child_nodes,
                ..
            }
            | Self::Unit {
                unit_status:
                    BootvineUnitStatus::Waiting
                    | BootvineUnitStatus::Running { .. }
                    | BootvineUnitStatus::NoJob,
                child_nodes,
                ..
            } => settled_forest(child_nodes),
        }
    }
}

fn settled_forest(forest: Vec<BootTreeNode>) -> Vec<BootTreeNode> {
    forest
        .into_iter()
        .flat_map(BootTreeNode::settled_nodes)
        .collect()
}

impl<Timeline: BootTimeline> From<&UnitRecord<Timeline>> for UnitSummary {
    fn from(record: &UnitRecord<Timeline>) -> Self {
        Self {
            display_label: display_label(&record.facts),
            state_words: record.manager_words().join(": "),
            unit_description: shown_description(&record.facts),
            drawing: Timeline::Manager::unit_drawing(&record.facts.name),
        }
    }
}

impl BootTreeNode {
    #[must_use]
    pub fn summary(&self) -> &UnitSummary {
        match self {
            Self::RootTarget { target, .. } => target,
            Self::Unit { unit, .. } => unit,
        }
    }

    #[must_use]
    pub fn folded_chain(&self) -> &[String] {
        match self {
            Self::RootTarget { .. } => &[],
            Self::Unit { folded_chain, .. } => folded_chain,
        }
    }

    #[must_use]
    pub fn child_nodes(&self) -> &[Self] {
        match self {
            Self::RootTarget { child_nodes, .. } | Self::Unit { child_nodes, .. } => child_nodes,
        }
    }

    pub fn depth_first(forest: &[Self]) -> impl Iterator<Item = &Self> {
        let mut pending: Vec<&Self> = forest.iter().rev().collect();
        from_fn(move || {
            let node = pending.pop()?;
            pending.extend(node.child_nodes().iter().rev());
            Some(node)
        })
    }
}

fn without_cycles<Timeline: BootTimeline>(
    mut waiting_graph: WaitingGraph<'_, Timeline>,
) -> WaitingGraph<'_, Timeline> {
    let cycle_edges: HashSet<_> = greedy_feedback_arc_set(&waiting_graph)
        .map(|edge| edge.id())
        .collect();
    waiting_graph.retain_edges(|_, edge| !cycle_edges.contains(&edge));
    waiting_graph
}

fn nesting_graph<'units, Timeline: BootTimeline>(
    acyclic_graph: &WaitingGraph<'units, Timeline>,
) -> NestingGraph<'units, Timeline> {
    let topological_order =
        toposort(acyclic_graph, None).expect("removing the feedback arcs leaves no cycle");
    let (toposorted_graph, _) =
        dag_to_toposorted_adjacency_list::<_, u32>(acyclic_graph, &topological_order);
    let (reduced_graph, _) = dag_transitive_reduction_closure(&toposorted_graph);
    let mut nesting_edges: Vec<NestingEdge> = reduced_graph
        .edge_references()
        .map(|edge| NestingEdge {
            waiter: topological_order[edge.source().index()],
            dependency: topological_order[edge.target().index()],
        })
        .collect();
    nesting_edges.sort_by(|left, right| {
        left.waiter
            .cmp(&right.waiter)
            .then_with(|| left.dependency.cmp(&right.dependency))
    });
    let mut nesting = NestingGraph::<Timeline>::new();
    acyclic_graph.node_weights().for_each(|unit| {
        nesting.add_node(*unit);
    });
    nesting_edges.iter().for_each(|edge| {
        nesting.add_edge(
            acyclic_graph[edge.waiter],
            acyclic_graph[edge.dependency],
            (),
        );
    });
    nesting
}

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    #[must_use]
    pub fn waiting_forest(&self, finished_since: Duration) -> Vec<BootTreeNode> {
        self.forest(finished_since, FinishedLeafRoots::Dropped)
    }

    pub(crate) fn settled_forest(&self, finished_since: Duration) -> Vec<BootTreeNode> {
        settled_forest(self.forest(finished_since, FinishedLeafRoots::Kept))
    }

    fn forest(
        &self,
        finished_since: Duration,
        finished_leaf_roots: FinishedLeafRoots,
    ) -> Vec<BootTreeNode> {
        let drawn = |node: BootTreeNode| match finished_leaf_roots {
            FinishedLeafRoots::Dropped => drawn_root(node),
            FinishedLeafRoots::Kept => Some(node),
        };
        let nesting = nesting_graph::<Timeline>(&without_cycles::<Timeline>(
            self.waiting_graph(finished_since),
        ));
        let root_target: Vec<&UnitNameOf<Timeline>> = self
            .root
            .unit()
            .filter(|root| nesting.contains_node(root))
            .into_iter()
            .collect();
        let unwaited_units: Vec<&UnitNameOf<Timeline>> = match self.phase_drawing().unwaited_units {
            BootvineUnwaitedUnits::Hidden => Vec::new(),
            BootvineUnwaitedUnits::Drawn => nesting
                .nodes()
                .filter(|unit| {
                    !root_target.contains(unit)
                        && nesting.neighbors_directed(unit, Incoming).next().is_none()
                })
                .collect(),
        };
        let children_of = depth_first_children::<Timeline>(
            &nesting,
            root_target.iter().chain(&unwaited_units).copied(),
        );
        root_target
            .iter()
            .filter_map(|root| drawn(self.tree_node(root, &children_of)))
            .map(marked_root_target)
            .chain(
                unwaited_units
                    .iter()
                    .filter_map(|unit| drawn(self.tree_node(unit, &children_of))),
            )
            .collect()
    }

    fn tree_node(
        &self,
        unit: &UnitNameOf<Timeline>,
        children_of: &HashMap<&UnitNameOf<Timeline>, Vec<&UnitNameOf<Timeline>>>,
    ) -> BootTreeNode {
        let record = &self.units[unit];
        let mut child_units = children_of.get(unit).cloned().unwrap_or_default();
        child_units.sort_by(|left, right| self.sibling_order(left, right));
        BootTreeNode::Unit {
            unit: UnitSummary::from(record),
            unit_status: BootvineUnitStatus::from(record),
            folded_chain: Vec::new(),
            child_nodes: child_units
                .into_iter()
                .map(|child| self.tree_node(child, children_of))
                .collect(),
        }
    }
}

fn depth_first_children<'units, Timeline: BootTimeline>(
    nesting: &NestingGraph<'units, Timeline>,
    roots: impl Iterator<Item = &'units UnitNameOf<Timeline>>,
) -> HashMap<&'units UnitNameOf<Timeline>, Vec<&'units UnitNameOf<Timeline>>> {
    let mut children_of: HashMap<&UnitNameOf<Timeline>, Vec<&UnitNameOf<Timeline>>> =
        HashMap::new();
    depth_first_search(nesting, roots, |event| {
        if let DfsEvent::TreeEdge(waiter, dependency) = event {
            children_of.entry(waiter).or_default().push(dependency);
        }
    });
    children_of
}

#[derive(Clone, Copy)]
enum FinishedLeafRoots {
    Dropped,
    Kept,
}

fn drawn_root(node: BootTreeNode) -> Option<BootTreeNode> {
    match &node {
        BootTreeNode::Unit {
            unit_status: BootvineUnitStatus::Finished { .. } | BootvineUnitStatus::NoJob,
            child_nodes,
            ..
        } if child_nodes.is_empty() => None,
        BootTreeNode::Unit { .. } | BootTreeNode::RootTarget { .. } => Some(node),
    }
}

fn marked_root_target(node: BootTreeNode) -> BootTreeNode {
    match node {
        BootTreeNode::Unit {
            unit,
            unit_status,
            child_nodes,
            ..
        } if unit.drawing.role == BootvineUnitRole::Milestone => BootTreeNode::RootTarget {
            target: unit,
            target_progress: match unit_status {
                BootvineUnitStatus::Finished { .. } | BootvineUnitStatus::NoJob => {
                    RootTargetProgress::Reached
                }
                BootvineUnitStatus::Waiting
                | BootvineUnitStatus::Running { .. }
                | BootvineUnitStatus::Failed(_) => RootTargetProgress::Current,
            },
            child_nodes,
        },
        BootTreeNode::Unit { .. } | BootTreeNode::RootTarget { .. } => node,
    }
}
