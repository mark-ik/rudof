use crate::error::ValidationError;
use crate::ir::components::{RootClass, joined};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::rdf::instances::is_subclass;
use crate::validator::constraints::{Validator, apply, shared_message};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::term::Term;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashSet;
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for RootClass {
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
        let classes: Vec<S::Term> = self.classes().iter().cloned().map(Into::into).collect();
        apply(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |_, vn| Ok(!vn.is_iri() || !is_subclass(store, HashSet::from([vn.clone()]), &classes)?),
            |vn| shared_message(format!("{vn} is not {} or a subclass of it", joined(self.classes()))),
            maybe_path,
        )
    }
}
