use crate::types::MessageMap;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::LiteralsPropertyParser;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;

/// Parses the values of `sh:message`, if there are any.
pub(crate) fn message<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Option<MessageMap>> {
    LiteralsPropertyParser::new(ShaclVocab::sh_message()).map(|lits| {
        let messages = lits.into_iter().map(|lit| (lit.lang(), lit.lexical_form().to_string()));
        messages.fold(None, |map: Option<MessageMap>, (lang, text)| {
            Some(map.unwrap_or_default().with_message(lang, text))
        })
    })
}
