use crate::rdf_core::vocabs::RdfVocabulary;

/// The functions and operators of SPARQL, such as `sparql:concat`.
///
/// See <https://www.w3.org/TR/shacl12-node-expr/#sparql-functions>.
pub struct SparqlVocab;

impl RdfVocabulary for SparqlVocab {
    const BASE: &'static str = "http://www.w3.org/ns/sparql#";
}
