use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::iri_or_list;
use prefixmap::IriRef;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn datatype<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_datatype(),
        budget.clone(),
        iri_or_list(budget).map(|iris| ASTComponent::Datatype(iris.into_iter().map(IriRef::iri).collect())),
    )
}
