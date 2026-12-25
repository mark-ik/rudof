use crate::error::ValidationError;
use crate::ir::components::SomeValue;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator, failed_checks};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for SomeValue {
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
        let report = Reporter::new(component, shape, maybe_path);
        let some_shape = shapes_graph.get_shape_from_idx_e(self.shape())?;
        let mut outcome = ValidationOutcome::new();
        for (focus, nodes) in value_nodes.iter() {
            let mut details = Vec::new();
            let mut failure = None;
            let mut conforming = None;
            for node in nodes.iter() {
                match failed_checks(node, some_shape, shape, store, engine, shapes_graph) {
                    Ok(None) => {
                        conforming = Some(node);
                        break;
                    },
                    Ok(Some(results)) => details.extend(results),
                    Err(ValidationError::Cancelled) => return Err(ValidationError::Cancelled),
                    // Counts only if no value node conforms, as their order is not defined
                    Err(error) => failure = failure.or(Some(error)),
                }
            }
            let focus = S::term_as_object(focus)?;
            match (conforming, failure) {
                (Some(node), _) => outcome.push_evidence(report.evidence(focus, Some(S::term_as_object(node)?))),
                (None, Some(error)) => return Err(error),
                (None, None) => {
                    let message = format!("No value conforms to the shape {}", some_shape.id());
                    outcome.push_violation(report.result(focus, None, message).with_details(details));
                },
            }
        }
        Ok(outcome)
    }
}
