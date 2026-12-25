use crate::ShapeLabelIdx;
use petgraph::graphmap::GraphMap;
use petgraph::visit::EdgeRef;
use petgraph::visit::IntoEdgeReferences;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Display;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct DependencyGraph {
    graph: GraphMap<ShapeLabelIdx, PosNeg, petgraph::Directed>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an edge from `from` to `to`. If there is already an edge between
    /// them, the edge is negative if one of the two is negative: a later positive
    /// edge doesn't hide a negation (e.g. in `:S @:T AND NOT @:T`)
    pub fn add_edge(&mut self, from: ShapeLabelIdx, to: ShapeLabelIdx, pos_neg: PosNeg) {
        let pos_neg = match self.graph.edge_weight(from, to) {
            Some(PosNeg::Neg) => PosNeg::Neg,
            _ => pos_neg,
        };
        self.graph.add_edge(from, to, pos_neg);
    }

    pub fn neg_cycles(&self) -> Vec<Vec<(ShapeLabelIdx, ShapeLabelIdx, Vec<ShapeLabelIdx>)>> {
        let components = self.components();
        let number = numbers(&components);
        let mut result = Vec::new();
        for component in &components {
            let mut neg_cycle = Vec::new();
            for node in component {
                let mut edges = self.graph.edges_directed(*node, petgraph::Direction::Outgoing);
                if let Some(edge) = edges.find(|it| it.weight().is_neg() && number[&it.target()] == number[node]) {
                    neg_cycle.push((*node, edge.target(), component.clone()));
                }
            }
            if !neg_cycle.is_empty() {
                result.push(neg_cycle);
            }
        }
        result
    }

    pub fn has_neg_cycle(&self) -> bool {
        let components = self.components();
        let number = numbers(&components);
        let mut edges = self.graph.all_edges();
        edges.any(|(from, to, pos_neg)| pos_neg.is_neg() && number[&from] == number[&to])
    }

    /// The shapes that an odd number of negative edges leads to, counted in each component from the first shape that
    /// `is_start` holds for, or else from its first one.
    pub(crate) fn negated(&self, is_start: impl Fn(&ShapeLabelIdx) -> bool) -> HashSet<ShapeLabelIdx> {
        let mut negated = HashSet::new();
        for component in self.components().into_iter().filter(|it| it.len() > 1) {
            let start = component.iter().filter(|it| is_start(it)).min();
            let mut next: Vec<_> = start.or(component.iter().min()).copied().into_iter().collect();
            let mut waiting: HashSet<_> = component.iter().copied().filter(|it| !next.contains(it)).collect();
            while let Some(from) = next.pop() {
                for (_, to, sign) in self.graph.edges(from).filter(|(_, to, _)| waiting.remove(to)) {
                    if sign.is_neg() != negated.contains(&from) {
                        negated.insert(to);
                    }
                    next.push(to);
                }
            }
        }
        negated
    }

    /// The strongly connected components. `tarjan_scc` would recurse once for each shape along a chain.
    fn components(&self) -> Vec<Vec<ShapeLabelIdx>> {
        petgraph::algo::kosaraju_scc(&self.graph)
    }

    pub fn all_edges(&self) -> DependencyGraphIter<'_> {
        DependencyGraphIter {
            inner: self.graph.all_edges(),
        }
    }
}

impl Display for DependencyGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (source, target, posneg) in self.graph.edge_references() {
            writeln!(f, "{source} -{posneg}-> {target} ",)?;
        }
        Ok(())
    }
}

/// The number of its component for each shape
fn numbers(components: &[Vec<ShapeLabelIdx>]) -> HashMap<ShapeLabelIdx, usize> {
    let numbered = components.iter().enumerate();
    numbered
        .flat_map(|(number, shapes)| shapes.iter().map(move |idx| (*idx, number)))
        .collect()
}

/// Iterator over the edges of the dependency graph.
/// The iterator yields tuples of the form (from, posneg, to).
pub struct DependencyGraphIter<'a> {
    inner: petgraph::graphmap::AllEdges<'a, ShapeLabelIdx, PosNeg, petgraph::Directed>,
}
impl Iterator for DependencyGraphIter<'_> {
    type Item = (ShapeLabelIdx, PosNeg, ShapeLabelIdx);

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|(from, to, posneg)| (from, *posneg, to))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PosNeg {
    #[default]
    Pos,
    Neg,
}

impl PosNeg {
    pub fn is_pos(&self) -> bool {
        matches!(self, PosNeg::Pos)
    }

    pub fn is_neg(&self) -> bool {
        matches!(self, PosNeg::Neg)
    }

    pub fn pos() -> PosNeg {
        PosNeg::Pos
    }

    pub fn neg() -> PosNeg {
        PosNeg::Neg
    }

    #[must_use]
    pub fn change(&self) -> PosNeg {
        match self {
            PosNeg::Pos => PosNeg::Neg,
            PosNeg::Neg => PosNeg::Pos,
        }
    }
}

impl Display for PosNeg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PosNeg::Pos => write!(f, "[+]"),
            PosNeg::Neg => write!(f, "[-]"),
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_neg_cycle_no() {
        use super::*;

        let mut graph = DependencyGraph::new();
        graph.add_edge(ShapeLabelIdx::from(0), ShapeLabelIdx::from(1), PosNeg::Pos);
        graph.add_edge(ShapeLabelIdx::from(1), ShapeLabelIdx::from(0), PosNeg::Pos);
        assert!(!graph.has_neg_cycle());
    }

    #[test]
    fn test_neg_cycle_yes() {
        use super::*;

        let mut graph = DependencyGraph::new();
        graph.add_edge(ShapeLabelIdx::from(0), ShapeLabelIdx::from(1), PosNeg::Pos);
        graph.add_edge(ShapeLabelIdx::from(1), ShapeLabelIdx::from(0), PosNeg::Neg);
        assert!(graph.has_neg_cycle());
    }
}
