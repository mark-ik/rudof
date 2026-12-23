use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::{term_as, term_to_concrete_literal};
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn max_inclusive<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_max_inclusive(),
        budget,
        term_as(term_to_concrete_literal::<RDF>).map(ASTComponent::MaxInclusive),
    )
}
