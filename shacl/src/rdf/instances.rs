//! SHACL instances and subclasses: <https://www.w3.org/TR/shacl12-core/#dfn-shacl-instance>

use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfsVocab};
use rudof_rdf::rdf_core::{NeighsRDF, RDFError};
use std::collections::HashSet;

/// Whether `node` is a SHACL instance of one of `classes`: whether it has
/// `rdf:type/rdfs:subClassOf*` that class, at any depth of `rdfs:subClassOf`.
pub(crate) fn is_instance<S: NeighsRDF>(store: &S, node: &S::Term, classes: &[S::Term]) -> Result<bool, RDFError> {
    if S::term_as_subject(node).is_err() {
        return Ok(false);
    }
    let rdf_type: S::IRI = RdfVocab::rdf_type().into();
    is_subclass(store, store.objects_for(node, &rdf_type)?, classes)
}

/// Whether one of `nodes` is one of `classes`, or has `rdfs:subClassOf+` it.
pub(crate) fn is_subclass<S: NeighsRDF>(
    store: &S,
    nodes: HashSet<S::Term>,
    classes: &[S::Term],
) -> Result<bool, RDFError> {
    let subclass_of: S::IRI = RdfsVocab::rdfs_subclass_of_str().into();
    let mut pending: Vec<S::Term> = nodes.iter().cloned().collect();
    let mut seen = nodes;

    while let Some(current) = pending.pop() {
        if classes.contains(&current) {
            return Ok(true);
        }
        if S::term_as_subject(&current).is_err() {
            continue;
        }
        for superclass in store.objects_for(&current, &subclass_of)? {
            if seen.insert(superclass.clone()) {
                pending.push(superclass);
            }
        }
    }
    Ok(false)
}
