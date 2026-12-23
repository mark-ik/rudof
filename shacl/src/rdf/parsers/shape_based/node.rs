use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ParseBudget, TermParser};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn node<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_shape(ShaclVocab::sh_node(), budget, ASTComponent::Node)
}

pub(crate) fn some_value<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_shape(ShaclVocab::sh_some_value(), budget, ASTComponent::SomeValue)
}

/// Parses the constraints of a parameter whose values are shapes.
pub(crate) fn constraint_per_shape<RDF: FocusRDF>(
    parameter: IriS,
    budget: Arc<ParseBudget>,
    component: fn(Object) -> ASTComponent,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        parameter,
        budget,
        TermParser::new().flat_map(move |t| {
            let shape =
                RDF::term_as_object(&t).map_err(|_| RDFError::FailedTermToObjectError { term: t.to_string() })?;
            Ok(component(shape))
        }),
    )
}
