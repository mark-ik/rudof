use crate::error::ValidationError;
use crate::ir::components::And;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for And {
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
        let no_message = Arc::default();

        for (fnode, nodes) in value_nodes.iter() {
            let fnode_obj = Arc::new(S::term_as_object(fnode)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let focus_nodes = FocusNodes::single(node.clone());
                let mut conforms = true;
                let mut details = Vec::new();

                for idx in self.shapes().iter() {
                    let and_shape = shapes_graph.get_shape_from_idx_e(idx)?;
                    let inner_results =
                        and_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?;
                    if !engine.conforms(&inner_results) {
                        conforms = false;
                        details = inner_results
                            .violations()
                            .iter()
                            .cloned()
                            .map(ValidationResult::without_details)
                            .collect();
                        break;
                    }
                }

                let node_obj = S::term_as_object(node).ok();
                if conforms {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), node_obj));
                } else {
                    let result = report.result_with(fnode_obj.clone(), node_obj, Arc::clone(&no_message));
                    outcome.push_violation(result.with_details(details));
                }
            }
        }

        Ok(outcome)
    }
}
