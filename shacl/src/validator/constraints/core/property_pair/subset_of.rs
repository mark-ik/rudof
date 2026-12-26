use crate::error::ValidationError;
use crate::ir::components::SubsetOf;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::core::property_pair::leads_to;
use crate::validator::constraints::{Validator, apply, shared_message};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for SubsetOf {
    fn validate(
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
        let leads_to = leads_to(store, self.path());
        let message = format!("SubsetOf failed. Values are not a subset of path {}", self.path());
        let message = shared_message(message);
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |focus, node| Ok(!leads_to(focus, node)?),
            |_| message.clone(),
            maybe_path,
        )
    }
}
