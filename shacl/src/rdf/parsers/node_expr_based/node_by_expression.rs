use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, with_overrides};
use crate::rdf::parsers::node_expr::NodeExprsPropertyParser;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn node_by_expression<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    let property = ShaclVocab::sh_node_by_expression();
    with_overrides(
        property.clone(),
        budget.clone(),
        NodeExprsPropertyParser::new(property, budget).map(|ns| {
            ns.into_iter()
                .map(|(source, expr)| (source, ASTComponent::NodeByExpression(expr)))
                .collect()
        }),
    )
}
