use crate::error::ValidationError;
use crate::ir::components::Or;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator, shared_message};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::FocusNodes;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Or {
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
        let message = shared_message("OR not satisfied".to_owned());

        for (fnode, nodes) in value_nodes.iter() {
            let fnode_obj = Arc::new(S::term_as_object(fnode)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let focus_nodes = FocusNodes::single(node.clone());
                let mut conforms = false;
                let mut details = Vec::new();
                for idx in self.shapes().iter() {
                    let or_shape = shapes_graph.get_shape_from_idx_e(idx)?;
                    let inner_results =
                        or_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?;
                    if engine.conforms(&inner_results) {
                        conforms = true;
                        break;
                    }
                    details.extend(
                        inner_results
                            .violations()
                            .iter()
                            .cloned()
                            .map(ValidationResult::without_details),
                    );
                }
                let node_obj = S::term_as_object(node).ok();
                if conforms {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), node_obj));
                } else {
                    let result = report.result_with(fnode_obj.clone(), node_obj, message.clone());
                    outcome.push_violation(result.with_details(details));
                }
            }
        }

        Ok(outcome)
    }
}
