use std::{
    collections::{HashMap, HashSet},
    iter::from_fn,
    time::Duration,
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
    BootTracker, Phase, UnitDescription, UnitFacts, UnitKind, UnitStatus,
    unit_facts::{display_label, shown_description},
    waiting_graph::WaitingGraph,
};

type NestingGraph<'units> = DiGraphMap<&'units str, ()>;

struct NestingEdge {
    waiter: NodeIndex,
    dependency: NodeIndex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitSummary {
    pub display_label: String,
    pub unit_description: UnitDescription,
    pub unit_kind: UnitKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageProgress {
    Reached,
    Current,
    Upcoming,
}

#[derive(Clone, Debug)]
pub enum BootTreeNode {
    Stage {
        target: UnitSummary,
        stage_progress: StageProgress,
        child_nodes: Vec<BootTreeNode>,
    },
    Unit {
        unit: UnitSummary,
        unit_status: UnitStatus,
        folded_chain: Vec<String>,
        child_nodes: Vec<BootTreeNode>,
    },
}

impl From<&UnitFacts> for UnitSummary {
    fn from(facts: &UnitFacts) -> Self {
        Self {
            display_label: display_label(facts),
            unit_description: shown_description(facts),
            unit_kind: facts.kind,
        }
    }
}

impl BootTreeNode {
    #[must_use]
    pub fn summary(&self) -> &UnitSummary {
        match self {
            Self::Stage { target, .. } => target,
            Self::Unit { unit, .. } => unit,
        }
    }

    #[must_use]
    pub fn folded_chain(&self) -> &[String] {
        match self {
            Self::Stage { .. } => &[],
            Self::Unit { folded_chain, .. } => folded_chain,
        }
    }

    #[must_use]
    pub fn child_nodes(&self) -> &[Self] {
        match self {
            Self::Stage { child_nodes, .. } | Self::Unit { child_nodes, .. } => child_nodes,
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

fn without_cycles(mut waiting_graph: WaitingGraph<'_>) -> WaitingGraph<'_> {
    let cycle_edges: HashSet<_> = greedy_feedback_arc_set(&waiting_graph)
        .map(|edge| edge.id())
        .collect();
    waiting_graph.retain_edges(|_, edge| !cycle_edges.contains(&edge));
    waiting_graph
}

fn nesting_graph<'units>(acyclic_graph: &WaitingGraph<'units>) -> NestingGraph<'units> {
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
    let mut nesting = NestingGraph::new();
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

impl BootTracker {
    #[must_use]
    pub fn waiting_forest(&self, finished_since: Duration) -> Vec<BootTreeNode> {
        let nesting = nesting_graph(&without_cycles(self.waiting_graph(finished_since)));
        let stages: Vec<&str> = self
            .milestone_targets
            .iter()
            .map(String::as_str)
            .chain(
                self.root
                    .unit()
                    .filter(|root| !self.milestone_targets.iter().any(|target| target == root)),
            )
            .filter(|stage| nesting.contains_node(stage))
            .collect();
        let unwaited_units: Vec<&str> = match self.phase {
            Phase::User => Vec::new(),
            Phase::Initrd | Phase::Host | Phase::Shutdown => nesting
                .nodes()
                .filter(|unit| {
                    !stages.contains(unit)
                        && nesting.neighbors_directed(unit, Incoming).next().is_none()
                })
                .collect(),
        };
        let children_of =
            depth_first_children(&nesting, stages.iter().chain(&unwaited_units).copied());
        let nested_units: HashSet<&str> = children_of.values().flatten().copied().collect();
        let stage_nodes: Vec<BootTreeNode> = stages
            .iter()
            .filter(|stage| !nested_units.contains(*stage))
            .filter_map(|stage| drawn_root(self.tree_node(stage, &children_of)))
            .collect();
        marked_stages(stage_nodes)
            .chain(
                unwaited_units
                    .iter()
                    .filter_map(|unit| drawn_root(self.tree_node(unit, &children_of))),
            )
            .collect()
    }

    fn tree_node(&self, unit: &str, children_of: &HashMap<&str, Vec<&str>>) -> BootTreeNode {
        let record = &self.units[unit];
        let mut child_units = children_of.get(unit).cloned().unwrap_or_default();
        child_units.sort_by(|left, right| self.sibling_order(left, right));
        BootTreeNode::Unit {
            unit: UnitSummary::from(&record.facts),
            unit_status: UnitStatus::from(record),
            folded_chain: Vec::new(),
            child_nodes: child_units
                .into_iter()
                .map(|child| self.tree_node(child, children_of))
                .collect(),
        }
    }
}

fn depth_first_children<'units>(
    nesting: &NestingGraph<'units>,
    roots: impl Iterator<Item = &'units str>,
) -> HashMap<&'units str, Vec<&'units str>> {
    let mut children_of: HashMap<&str, Vec<&str>> = HashMap::new();
    depth_first_search(nesting, roots, |event| {
        if let DfsEvent::TreeEdge(waiter, dependency) = event {
            children_of.entry(waiter).or_default().push(dependency);
        }
    });
    children_of
}

fn marked_stages(stage_nodes: Vec<BootTreeNode>) -> impl Iterator<Item = BootTreeNode> {
    let current_stage = stage_nodes.iter().position(|node| {
        node.summary().unit_kind == UnitKind::Target
            && !matches!(
                node,
                BootTreeNode::Unit {
                    unit_status: UnitStatus::Finished { .. } | UnitStatus::NoJob,
                    ..
                }
            )
    });
    stage_nodes
        .into_iter()
        .enumerate()
        .map(move |(position, node)| {
            let stage_progress = match (&node, current_stage) {
                (
                    BootTreeNode::Unit {
                        unit_status: UnitStatus::Finished { .. } | UnitStatus::NoJob,
                        ..
                    },
                    _,
                ) => StageProgress::Reached,
                (_, Some(current)) if current == position => StageProgress::Current,
                (BootTreeNode::Unit { .. } | BootTreeNode::Stage { .. }, _) => {
                    StageProgress::Upcoming
                }
            };
            into_stage(node, stage_progress)
        })
}

fn drawn_root(node: BootTreeNode) -> Option<BootTreeNode> {
    match &node {
        BootTreeNode::Unit {
            unit_status: UnitStatus::Finished { .. } | UnitStatus::NoJob,
            child_nodes,
            ..
        } if child_nodes.is_empty() => None,
        BootTreeNode::Unit { .. } | BootTreeNode::Stage { .. } => Some(node),
    }
}

fn into_stage(node: BootTreeNode, stage_progress: StageProgress) -> BootTreeNode {
    match node {
        BootTreeNode::Unit {
            unit, child_nodes, ..
        } if unit.unit_kind == UnitKind::Target => BootTreeNode::Stage {
            target: unit,
            stage_progress,
            child_nodes,
        },
        BootTreeNode::Unit { .. } | BootTreeNode::Stage { .. } => node,
    }
}
