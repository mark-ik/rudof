//! The SPARQL queries of a shapes graph.

#[cfg(feature = "sparql-constraints")]
mod algebra;
#[cfg(feature = "sparql-constraints")]
mod calls;
#[cfg(feature = "sparql-constraints")]
mod prebind;
#[cfg(test)]
#[cfg(feature = "sparql-constraints")]
mod prebind_test;

use prefixmap::PrefixMap;

#[cfg(feature = "sparql-constraints")]
pub use prebind::PreboundQuery;

/// The declarations of `prefixes`, to put before a query.
pub(crate) fn prefix_header(prefixes: &PrefixMap) -> String {
    prefixes
        .iter()
        .map(|(prefix, iri)| format!("PREFIX {prefix}: <{iri}>\n"))
        .collect()
}
