use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::iri_or_list;
use crate::types::NodeKind;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn node_kind<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_node_kind(),
        budget.clone(),
        iri_or_list(budget).flat_map(|iris| {
            iris.iter()
                .map(node_kind_of)
                .collect::<Result<_, _>>()
                .map(ASTComponent::NodeKind)
        }),
    )
}

fn node_kind_of(iri: &IriS) -> Result<NodeKind, RDFError> {
    match iri.as_str() {
        ShaclVocab::SH_IRI => Ok(NodeKind::Iri),
        ShaclVocab::SH_LITERAL => Ok(NodeKind::Lit),
        ShaclVocab::SH_BLANK_NODE => Ok(NodeKind::BNode),
        ShaclVocab::SH_BLANK_NODE_OR_IRI => Ok(NodeKind::BNodeOrIri),
        ShaclVocab::SH_BLANK_NODE_OR_LITERAL => Ok(NodeKind::BNodeOrLit),
        ShaclVocab::SH_IRI_OR_LITERAL => Ok(NodeKind::IriOrLit),
        ShaclVocab::SH_TRIPLE_TERM => Ok(NodeKind::TripleTerm),
        _ => Err(RDFError::DefaultError {
            msg: format!("Unknown node kind: {iri}"),
        }),
    }
}
