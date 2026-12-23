use crate::ast::ASTNodeExpr;
use crate::rdf::parsers::constraint::with_overrides;
use crate::types::Overrides;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ApplyRdfParser, ParseBudget};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn property<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<(Object, Option<Overrides<ASTNodeExpr>>)>> {
    with_overrides(
        ShaclVocab::sh_property(),
        budget,
        ApplyRdfParser::new(|rdf: &mut RDF| {
            let shape = rdf.get_focus().ok_or(RDFError::NoFocusNodeError)?;
            let values = rdf.objects_for(shape, &ShaclVocab::sh_property().into())?;
            let property_shapes = values.iter().map(|value| {
                if rdf.objects_for(value, &ShaclVocab::sh_path().into())?.is_empty() {
                    return Err(RDFError::DefaultError {
                        msg: format!("{shape} has a value for sh:property without a sh:path: {value}"),
                    });
                }
                let property_shape = RDF::term_as_object(value)?;
                Ok((property_shape.clone(), property_shape))
            });
            property_shapes.collect::<Result<Vec<_>, _>>()
        }),
    )
}
