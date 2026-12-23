use rudof_rdf::rdf_core::term::TermKind;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub enum NodeKind {
    Iri,
    Lit,
    BNode,
    BNodeOrIri,
    BNodeOrLit,
    IriOrLit,
    TripleTerm,
}

impl NodeKind {
    /// Whether the terms of `kind` have this node kind.
    pub fn includes(&self, kind: &TermKind) -> bool {
        match kind {
            TermKind::Iri => matches!(self, NodeKind::Iri | NodeKind::BNodeOrIri | NodeKind::IriOrLit),
            TermKind::BlankNode => matches!(self, NodeKind::BNode | NodeKind::BNodeOrIri | NodeKind::BNodeOrLit),
            TermKind::Literal => matches!(self, NodeKind::Lit | NodeKind::BNodeOrLit | NodeKind::IriOrLit),
            TermKind::Triple => matches!(self, NodeKind::TripleTerm),
        }
    }
}

impl Display for NodeKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            NodeKind::Iri => write!(f, "Iri"),
            NodeKind::Lit => write!(f, "Literal"),
            NodeKind::BNode => write!(f, "BlankNode"),
            NodeKind::BNodeOrIri => write!(f, "BlankNodeOrIri"),
            NodeKind::BNodeOrLit => write!(f, "BlankNodeOrLiteral"),
            NodeKind::IriOrLit => write!(f, "IriOrLiteral"),
            NodeKind::TripleTerm => write!(f, "TripleTerm"),
        }
    }
}
