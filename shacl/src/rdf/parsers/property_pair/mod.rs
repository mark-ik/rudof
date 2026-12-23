mod disjoint;
mod equals;
mod less_than;
mod less_than_or_equals;
mod subset_of;

pub(crate) use disjoint::disjoint;
pub(crate) use equals::equals;
pub(crate) use less_than::less_than;
pub(crate) use less_than_or_equals::less_than_or_equals;
pub(crate) use subset_of::subset_of;

use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ParseBudget, ShaclPathParser, TermParser};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::{FocusRDF, SHACLPath};
use std::sync::Arc;

/// Parses the values of `parameter`, which are SHACL property paths.
fn constraint_per_path<RDF: FocusRDF>(
    parameter: IriS,
    budget: Arc<ParseBudget>,
    component: fn(SHACLPath) -> ASTComponent,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        parameter,
        budget.clone(),
        TermParser::new()
            .then(move |path| ShaclPathParser::with_budget(path, budget.clone()))
            .map(component),
    )
}
