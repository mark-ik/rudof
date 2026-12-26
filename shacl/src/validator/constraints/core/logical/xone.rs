use crate::error::ValidationError;
use crate::ir::components::Xone;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Xone {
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
                let mut conforming_shapes = 0;
                // Only meaningful when no shape conforms: then these are the
                // reasons each alternative failed.
                let mut details = Vec::new();
                for idx in self.shapes().iter() {
                    let internal_shape = shapes_graph.get_shape_from_idx_e(idx)?;
                    let inner_results =
                        internal_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?;
                    if engine.conforms(&inner_results) {
                        conforming_shapes += 1;
                    } else {
                        details.extend(
                            inner_results
                                .violations()
                                .iter()
                                .cloned()
                                .map(ValidationResult::without_details),
                        );
                    }
                }
                if conforming_shapes > 0 {
                    details.clear();
                }
                let node_obj = S::term_as_object(node).ok();
                if conforming_shapes != 1 {
                    let msg = format!(
                        "Shape {}: Xone constraint not satisfied for node {node}. Number of conforming shapes: {conforming_shapes}",
                        shape.id()
                    );
                    let result = report.result(fnode_obj.clone(), node_obj, msg);
                    outcome.push_violation(result.with_details(details));
                } else {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), node_obj));
                }
            }
        }

        Ok(outcome)
    }
}
