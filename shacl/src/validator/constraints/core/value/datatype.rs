use crate::error::ValidationError;
use crate::ir::components::{Datatype, joined};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Validator, validate_with};
use crate::validator::engine::Engine;
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::term::literal::{ConcreteLiteral, Literal};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;

impl<S: NeighsRDF + Debug> Validator<S> for Datatype {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        _: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let prefixes = shapes_graph.prefix_map_for_messages();
        let names: Vec<_> = self.datatypes().iter().map(|d| prefixes.qualify(d)).collect();
        validate_with(
            component,
            shape,
            value_nodes,
            ValueNodeIteration,
            |vn| {
                let Ok(lit) = S::term_as_literal(vn) else {
                    return true;
                };
                let datatype = lit.datatype();
                !datatype.get_iri().is_ok_and(|iri| self.datatypes().contains(iri))
                    || matches!(
                        TryInto::<ConcreteLiteral>::try_into(lit),
                        Ok(ConcreteLiteral::WrongDatatypeLiteral { .. }) | Err(_)
                    )
            },
            &format!("Expected Datatype: {}", joined(&names)),
            maybe_path,
        )
    }
}
