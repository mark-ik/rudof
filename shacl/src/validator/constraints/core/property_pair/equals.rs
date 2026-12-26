use crate::error::ValidationError;
use crate::ir::components::Equals;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Equals {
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
        let mut outcome = ValidationOutcome::new();
        for (focus, nodes) in value_nodes.iter() {
            let others = store.objects_for_shacl_path(focus, self.path())?;
            let focus = Arc::new(S::term_as_object(focus)?);
            let missing = nodes.iter().map(|node| {
                let message = || format!("{node} is not a value of path {}", self.path());
                (node, (!others.contains(node)).then(message))
            });
            let added = others.iter().map(|other| {
                let message = || format!("Path {} also has the value {other}", self.path());
                (other, (!nodes.contains(other)).then(message))
            });
            let mut conforms = true;
            for (value, message) in missing.chain(added) {
                value_nodes.check_limits(shape, &outcome)?;
                let Some(message) = message else { continue };
                conforms = false;
                outcome.push_violation(report.result(focus.clone(), Some(S::term_as_object(value)?), message));
            }
            if conforms {
                outcome.push_evidence(report.evidence(focus, None));
            }
        }
        Ok(outcome)
    }
}
