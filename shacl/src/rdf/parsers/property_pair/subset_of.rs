use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ParseBudget, ShaclPathParser, TermParser};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

/// Parses the values of `sh:subsetOf`, which are SHACL property paths.
///
/// <https://www.w3.org/TR/shacl12-core/#SubsetOfConstraintComponent>
pub(crate) fn subset_of<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        ShaclVocab::sh_subset_of(),
        budget.clone(),
        TermParser::new()
            .then(move |path| ShaclPathParser::with_budget(path, budget.clone()))
            .map(ASTComponent::SubsetOf),
    )
}
