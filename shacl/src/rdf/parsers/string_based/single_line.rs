use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::{term_as, term_is_true};
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn single_line<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_single_line(),
        budget,
        term_as(term_is_true::<RDF>).map(ASTComponent::SingleLine),
    )
}
