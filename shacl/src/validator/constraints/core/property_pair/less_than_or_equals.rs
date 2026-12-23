use crate::error::ValidationError;
use crate::ir::components::LessThanOrEquals;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::core::property_pair::validate_order;
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::cmp::Ordering;
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for LessThanOrEquals {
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
        let report = Reporter::new(component, shape, maybe_path);
        validate_order(
            &report,
            store,
            value_nodes,
            self.path(),
            Ordering::is_le,
            "less than or equal to",
        )
    }
}
