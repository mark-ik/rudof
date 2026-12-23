use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::term_as;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_int;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn min_length<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_min_length(),
        budget,
        term_as(term_to_int::<RDF>).map(ASTComponent::MinLength),
    )
}
