use crate::ast::ASTComponent;
use crate::rdf::parsers::node_expr::single_node_expr;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn deactivated<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<ASTComponent>> {
    single_node_expr(ShaclVocab::sh_deactivated(), budget)
        .map(|expr| expr.map(ASTComponent::Deactivated).into_iter().collect())
}
