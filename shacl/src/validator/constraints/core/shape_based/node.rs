use crate::error::ValidationError;
use crate::ir::components::Node;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Node {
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
        let shape_idx = self.shape();
        let node_shape = shapes_graph.get_shape_from_idx_e(shape_idx)?;
        let report = Reporter::new(component, shape, maybe_path);

        for (fnode, nodes) in value_nodes.iter() {
            let fnode_obj = Arc::new(S::term_as_object(fnode)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let node_object = S::term_as_object(node)?;
                let focus_nodes = FocusNodes::single(node.clone());

                let inner_outcome = if engine.has_validated(&node_object, *shape_idx) {
                    engine.get_cached_outcome(&node_object, *shape_idx).unwrap_or_default()
                } else {
                    node_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?
                };

                if !engine.conforms(&inner_outcome) {
                    let msg = format!(
                        "Shape {}: value {node} does not conform to node shape {} (sh:node)",
                        shape.id(),
                        node_shape.id()
                    );
                    let details = inner_outcome.violations().iter().cloned();
                    let details = details.map(ValidationResult::without_details).collect();
                    let result = report.result(fnode_obj.clone(), Some(node_object), msg);
                    outcome.push_violation(result.with_details(details));
                } else {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), Some(node_object)));
                }
            }
        }

        Ok(outcome)
    }
}
