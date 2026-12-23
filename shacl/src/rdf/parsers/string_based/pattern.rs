use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::one_value_as;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ApplyRdfParser;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_string;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;

pub(crate) fn pattern<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Vec<ASTComponent>> {
    ApplyRdfParser::new(|rdf: &mut RDF| {
        let flags = one_value_as(rdf, &ShaclVocab::sh_flags(), term_to_string::<RDF>)?;
        let pattern = one_value_as(rdf, &ShaclVocab::sh_pattern(), term_to_string::<RDF>)?;
        Ok(pattern
            .map(|pattern| ASTComponent::Pattern { pattern, flags })
            .into_iter()
            .collect())
    })
}
