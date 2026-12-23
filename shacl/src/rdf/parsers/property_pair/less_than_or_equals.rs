use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::Constraint;
use crate::rdf::parsers::property_pair::constraint_per_path;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn less_than_or_equals<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_path(
        ShaclVocab::sh_less_than_or_equals(),
        budget,
        ASTComponent::LessThanOrEquals,
    )
}
