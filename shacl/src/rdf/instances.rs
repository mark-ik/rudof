//! SHACL instances and subclasses: <https://www.w3.org/TR/shacl12-core/#dfn-shacl-instance>

use rudof_iri::IriS;
use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfsVocab, ShaclVocab};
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

/// Whether `node` is a SHACL instance of `rdfs:Class` and of one of `shapes`, as those of
/// `sh:ShapeClass` are.
pub(crate) fn is_shape_and_class<S: NeighsRDF>(
    store: &S,
    node: &S::Term,
    shapes: impl IntoIterator<Item = IriS>,
) -> Result<bool, RDFError> {
    let shape_class: S::Term = ShaclVocab::sh_shape_class().into();
    let shapes = shapes.into_iter().map(Into::into).chain([shape_class.clone()]);
    Ok(is_instance(store, node, &shapes.collect::<Vec<_>>())?
        && is_instance(store, node, &[RdfsVocab::rdfs_class().into(), shape_class])?)
}

/// The SHACL superclasses of `class`: what it has `rdfs:subClassOf+`.
pub(crate) fn superclasses<S: NeighsRDF>(store: &S, class: &S::Term) -> Result<HashSet<S::Term>, RDFError> {
    let subclass_of: S::IRI = RdfsVocab::rdfs_subclass_of_str().into();
    let mut pending = vec![class.clone()];
    let mut superclasses = HashSet::new();
    while let Some(current) = pending.pop() {
        if S::term_as_subject(&current).is_err() {
            continue;
        }
        for superclass in store.objects_for(&current, &subclass_of)? {
            if superclasses.insert(superclass.clone()) {
                pending.push(superclass);
            }
        }
    }
    Ok(superclasses)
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
