use crate::error::ValidationError;
use crate::ir::components::{Class, joined};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::rdf::instances::is_instance;
use crate::types::MessageMap;
use crate::validator::constraints::{NativeValidator, apply, shared_message};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::Term;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::sync::Arc;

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
        let message = message(self);
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |_, vn| Ok(!is_instance(store, vn, &classes)?),
            |_| message.clone(),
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
        let has_class = |vn: &S::Term| {
            // A query cannot name a blank node
            let Some(node) = term_as_sparql::<S>(vn).filter(|_| vn.is_iri()) else {
                return Ok(is_instance(store, vn, &classes)?);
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
        let message = message(self);
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |_, vn| Ok(!has_class(vn)?),
            |_| message.clone(),
            maybe_path,
        )
    }
}

fn message(class: &Class) -> Arc<MessageMap> {
    shared_message(format!(
        "Class constraint not satisfied for class {}",
        joined(class.classes())
    ))
}
