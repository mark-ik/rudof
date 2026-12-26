use crate::error::ValidationError;
use crate::ir::components::ReifierShape;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator, failed_checks};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::term::Triple;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for ReifierShape {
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
        // A shape with another path does not compile
        let Some(path) = maybe_path.and_then(SHACLPath::pred) else {
            return Ok(outcome);
        };
        let path: S::IRI = path.clone().into();
        let report = Reporter::new(component, shape, maybe_path);
        let reifier_shape = shapes_graph.get_shape_from_idx_e(self.shape())?;
        for (focus, nodes) in value_nodes.iter() {
            let focus_object = Arc::new(S::term_as_object(focus)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let value = S::term_as_object(node)?;
                let mut results = Vec::new();
                let reifiers = reifiers_of(store, focus, &path, node)?;
                if reifiers.is_empty() && self.reification_required() {
                    let message = format!("{node} has no reifier");
                    results.push(report.result(focus_object.clone(), Some(value.clone()), message));
                }
                for reifier in reifiers {
                    let failed = failed_checks(&reifier, reifier_shape, shape, store, engine, shapes_graph)?;
                    if let Some(details) = failed {
                        let message = format!(
                            "{reifier}, a reifier of {node}, does not conform to the shape {}",
                            reifier_shape.id()
                        );
                        let result = report.result(focus_object.clone(), Some(value.clone()), message);
                        results.push(result.with_details(details));
                    }
                }
                if results.is_empty() {
                    outcome.push_evidence(report.evidence(focus_object.clone(), Some(value)));
                }
                results.into_iter().for_each(|result| outcome.push_violation(result));
            }
        }
        Ok(outcome)
    }
}

/// The reifiers of the triple `focus path node`, which does not have to be in the graph.
fn reifiers_of<S: NeighsRDF>(
    store: &S,
    focus: &S::Term,
    path: &S::IRI,
    node: &S::Term,
) -> Result<Vec<S::Term>, ValidationError> {
    // A literal is the subject of no triple
    let Ok(subject) = S::term_as_subject(focus) else {
        return Ok(Vec::new());
    };
    let triple = S::Triple::new(subject, path.clone(), node.clone());
    let reifiers = store
        .reifiers_of_triple(&triple)
        .map_err(ValidationError::new_graph_error::<S>)?;
    Ok(reifiers.map(|reifier| S::subject_as_term(&reifier)).collect())
}
