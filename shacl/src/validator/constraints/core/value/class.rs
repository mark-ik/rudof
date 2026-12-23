use crate::error::ValidationError;
use crate::ir::components::{Class, joined};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{NativeValidator, apply};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::Term;
use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfsVocab};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashSet;

#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::{BasicSparqlValidator, term_as_sparql};
#[cfg(feature = "sparql-constraints")]
use indoc::formatdoc;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::QueryRDF;
#[cfg(feature = "sparql-constraints")]
use std::fmt::Debug;

impl<S: NeighsRDF + 'static> NativeValidator<S> for Class {
    fn validate_native(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let classes: Vec<S::Term> = self.classes().iter().cloned().map(Into::into).collect();
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |_, vn| Ok(!is_shacl_instance(store, vn, &classes)?),
            |_| message(self),
            maybe_path,
        )
    }
}

#[cfg(feature = "sparql-constraints")]
impl<S: QueryRDF + NeighsRDF + Debug + 'static> BasicSparqlValidator<S> for Class {
    fn validate_sparql(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let classes: Vec<S::Term> = self.classes().iter().cloned().map(Into::into).collect();
        let is_instance = |vn: &S::Term| {
            // A query cannot name a blank node
            let Some(node) = term_as_sparql::<S>(vn).filter(|_| vn.is_iri()) else {
                return is_shacl_instance(store, vn, &classes);
            };
            let patterns = self
                .classes()
                .iter()
                .map(|class| format!("{{ {node} rdf:type/rdfs:subClassOf* <{class}> }}"));
            let query = formatdoc! {"
                PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
                PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
                ASK {{ {} }}
            ", patterns.collect::<Vec<_>>().join(" UNION ")};
            store.query_ask(&query).map_err(ValidationError::ask_query_error::<S>)
        };
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |_, vn| Ok(!is_instance(vn)?),
            |_| message(self),
            maybe_path,
        )
    }
}

fn message(class: &Class) -> String {
    format!("Class constraint not satisfied for class {}", joined(class.classes()))
}

/// Whether `node` is a SHACL instance of one of `classes`: whether it has
/// `rdf:type/rdfs:subClassOf*` that class, at any depth of `rdfs:subClassOf`.
fn is_shacl_instance<S: NeighsRDF>(store: &S, node: &S::Term, classes: &[S::Term]) -> Result<bool, ValidationError> {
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
) -> Result<bool, ValidationError> {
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
