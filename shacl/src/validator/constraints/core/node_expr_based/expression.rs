use crate::error::ValidationError;
use crate::ir::components::{EXPR_VALUE_VAR, Expression};
use crate::ir::{IRComponent, IRSchema, IRShape, Scope, node_expr_is_true};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for Expression {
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

        // This shape may be validated while an outer expression is being evaluated, whose step
        // count is put back after the ones counted here
        let outer_steps = engine.node_expr_state().steps;
        let result = self.validate_value_nodes(&mut outcome, &report, shape, store, engine, value_nodes, shapes_graph);
        engine.node_expr_state().steps = outer_steps;
        result?;

        Ok(outcome)
    }
}

impl Expression {
    fn validate_value_nodes<S: NeighsRDF + Debug>(
        &self,
        outcome: &mut ValidationOutcome,
        report: &Reporter<'_>,
        shape: &IRShape,
        store: &S,
        engine: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        shapes_graph: &IRSchema,
    ) -> Result<(), ValidationError> {
        for (fnode, nodes) in value_nodes.iter() {
            let fnode_obj = Arc::new(S::term_as_object(fnode)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, outcome)?;
                let node_obj = S::term_as_object(node)?;
                // The focus node of the shape is the focus node, and the value node is bound
                // to the scope variable `value`
                let scope = Scope::Variables(HashMap::from([(EXPR_VALUE_VAR.to_owned(), node.clone())]));

                engine.node_expr_state().steps = 0;
                let values = self.expr().evaluate(store, Some(fnode), &scope, engine, shapes_graph)?;

                if node_expr_is_true::<S>(&values) {
                    outcome.push_evidence(report.evidence(fnode_obj.clone(), Some(node_obj)));
                } else {
                    let msg = format!(
                        "Shape {}: the expression {} does not return true for value {node} (sh:expression)",
                        shape.id(),
                        self.expr()
                    );
                    let result = report.result(fnode_obj.clone(), Some(node_obj), msg);
                    outcome.push_violation(result.with_source_constraint(Some(self.source().clone())));
                }
            }
        }

        Ok(())
    }
}
