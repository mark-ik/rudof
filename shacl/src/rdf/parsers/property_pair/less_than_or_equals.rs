use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use prefixmap::IriRef;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{IriParser, ParseBudget};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn less_than_or_equals<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        ShaclVocab::sh_less_than_or_equals(),
        budget,
        IriParser::new().map(|iri: RDF::IRI| ASTComponent::LessThanOrEquals(IriRef::iri(iri.into()))),
    )
}
