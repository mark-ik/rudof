use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use crate::rdf::parsers::utils::term_to_value;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ParseBudget, TermParser};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn has_value<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        ShaclVocab::sh_has_value(),
        budget,
        TermParser::new().flat_map(|term| {
            let value = term_to_value::<RDF>(&term, "parsing hasValue")?;
            Ok(ASTComponent::HasValue(value))
        }),
    )
}
