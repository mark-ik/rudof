use crate::error::ValidationError;
use crate::ir::components::Disjoint;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::core::property_pair::leads_to;
use crate::validator::constraints::{Validator, apply, shared_message};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for Disjoint {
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
        let message = format!("Disjoint failed. Values are not disjoint with path {}", self.path());
        let message = shared_message(message);
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            leads_to(store, self.path()),
            |_| message.clone(),
            maybe_path,
        )
    }
}
