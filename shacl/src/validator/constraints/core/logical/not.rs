use crate::error::ValidationError;
use crate::ir::components::Not;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Not {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        engine: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let mut outcome = ValidationOutcome::new();
        let report = Reporter::new(component, shape, maybe_path);

        for (fnode, nodes) in value_nodes.iter() {
            let fnode_obj = Arc::new(S::term_as_object(fnode)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let focus_nodes = FocusNodes::single(node.clone());
                let not_shape = shapes_graph.get_shape_from_idx_e(self.shape())?;
                let inner_results = not_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?;
                let is_valid_inside = engine.conforms(&inner_results);
                let node_object = S::term_as_object(node).ok();
                if is_valid_inside {
                    let msg = format!(
                        "Shape: {}. NOT constraint not satisfied for focus node {fnode} and internal shape {}",
                        shape.id(),
                        not_shape.id()
                    );
                    outcome.push_violation(report.result(fnode_obj.clone(), node_object, msg));
                } else {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), node_object));
                }
            }
        }

        Ok(outcome)
    }
}
