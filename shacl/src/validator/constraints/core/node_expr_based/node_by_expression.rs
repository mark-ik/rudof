use crate::ast::error::ASTError;
use crate::error::{IRError, ValidationError};
use crate::ir::components::NodeByExpression;
use crate::ir::{IRComponent, IRSchema, IRShape, Scope};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for NodeByExpression {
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

impl NodeByExpression {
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
                // Each value node is the focus node of its own evaluation, with an empty scope
                engine.node_expr_state().steps = 0;
                let shapes = self
                    .expr()
                    .evaluate(store, Some(node), &Scope::default(), engine, shapes_graph)?;

                for produced in shapes {
                    let produced_obj = S::term_as_object(&produced)?;
                    let idx = *shapes_graph
                        .get_idx(&produced_obj)
                        .ok_or_else(|| IRError::from(ASTError::from(produced_obj.clone())))?;
                    let node_shape = shapes_graph.get_shape_from_idx_e(&idx)?;
                    let focus_nodes = FocusNodes::single(node.clone());

                    let inner_outcome = if engine.has_validated(&node_obj, idx) {
                        engine.get_cached_outcome(&node_obj, idx).unwrap_or_default()
                    } else {
                        node_shape.validate(store, engine, Some(&focus_nodes), Some(shape), shapes_graph)?
                    };

                    if engine.conforms(&inner_outcome) {
                        outcome.push_evidence(report.evidence(fnode_obj.clone(), Some(node_obj.clone())));
                    } else {
                        let msg = format!(
                            "Shape {}: value {node} does not conform to node shape {produced_obj} (sh:nodeByExpression)",
                            shape.id()
                        );
                        let details = inner_outcome.violations().iter().cloned();
                        let details = details.map(ValidationResult::without_details).collect();
                        let result = report.result(fnode_obj.clone(), Some(node_obj.clone()), msg);
                        let result = result.with_source_constraint(Some(produced_obj));
                        outcome.push_violation(result.with_details(details));
                    }
                }
            }
        }

        Ok(())
    }
}
