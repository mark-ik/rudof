use crate::error::ValidationError;
use crate::ir::components::SingleLine;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Validator, validate_with};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::term::literal::Literal;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for SingleLine {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        _: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        if !self.single_line() {
            return Ok(ValidationOutcome::new());
        }
        let is_line_break = |c| matches!(c, '\u{A}'..='\u{D}');
        validate_with(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |vn| S::term_as_literal(vn).is_ok_and(|literal| literal.lexical_form().contains(is_line_break)),
            "SingleLine constraint not satisfied: the value has a line break",
            maybe_path,
        )
    }
}
