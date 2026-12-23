use crate::ir::components::joined;
use crate::types::NodeKind;
use std::fmt::{Display, Formatter};

/// sh:nodeKind specifies a condition to be satisfied by the RDF node kind of
/// each value node, which is one of the given ones.
///
/// https://www.w3.org/TR/shacl12-core/#NodeKindConstraintComponent
#[derive(Debug, Clone)]
pub struct Nodekind {
    node_kinds: Vec<NodeKind>,
}

impl Nodekind {
    pub fn new(node_kinds: Vec<NodeKind>) -> Self {
        Nodekind { node_kinds }
    }

    pub fn node_kinds(&self) -> &[NodeKind] {
        &self.node_kinds
    }
}

impl Display for Nodekind {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "NodeKind: {}", joined(self.node_kinds()))
    }
}
