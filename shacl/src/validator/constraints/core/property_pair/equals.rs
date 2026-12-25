use crate::error::ValidationError;
use crate::ir::components::Equals;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::types::MessageMap;
use crate::validator::constraints::Validator;
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::{Evidence, ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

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
        let component = Object::iri(component.into());
        let mut outcome = ValidationOutcome::new();
        for (focus, nodes) in value_nodes.iter() {
            let others = store.objects_for_shacl_path(focus, self.path())?;
            let focus = S::term_as_object(focus)?;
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
                value_nodes.check_stop()?;
                let Some(message) = message else { continue };
                conforms = false;
                outcome.push_violation(
                    ValidationResult::new(focus.clone(), component.clone(), shape.severity().clone())
                        .with_source(Some(shape.id().clone()))
                        .with_message(MessageMap::from(message))
                        .with_path(maybe_path.cloned())
                        .with_value(Some(S::term_as_object(value)?)),
                );
            }
            if conforms {
                outcome.push_evidence(
                    Evidence::new(focus, component.clone())
                        .with_source(Some(shape.id().clone()))
                        .with_path(maybe_path.cloned()),
                );
            }
        }
        Ok(outcome)
    }
}
