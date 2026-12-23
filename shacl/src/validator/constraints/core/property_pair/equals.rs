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
            let missing = nodes.iter().filter(|node| !others.contains(node));
            let added = others.iter().filter(|other| !nodes.contains(other));
            let violations = missing
                .map(|node| (node, format!("{node} is not a value of path {}", self.path())))
                .chain(added.map(|other| (other, format!("Path {} also has the value {other}", self.path()))));
            let mut conforms = true;
            for (value, message) in violations {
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
