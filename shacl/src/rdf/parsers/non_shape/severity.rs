use crate::rdf::parsers::constraint::one_value_as;
use crate::types::Severity;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ApplyRdfParser;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_iri;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;

pub(crate) fn severity<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Option<Severity>> {
    ApplyRdfParser::new(|rdf: &mut RDF| {
        let severity = one_value_as(rdf, &ShaclVocab::sh_severity(), term_to_iri::<RDF>)?;
        Ok(severity.as_ref().map(Severity::from))
    })
}
