use crate::ast::ASTNodeExpr;
use crate::rdf::parsers::constraint::with_overrides;
use crate::types::Overrides;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ObjectsPropertyParser, ParseBudget};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn property<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<(Object, Option<Overrides<ASTNodeExpr>>)>> {
    with_overrides(
        ShaclVocab::sh_property(),
        budget,
        ObjectsPropertyParser::new(ShaclVocab::sh_property())
            .map(|shapes| shapes.into_iter().map(|shape| (shape.clone(), shape)).collect()),
    )
}
