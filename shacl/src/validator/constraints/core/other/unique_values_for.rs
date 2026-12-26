use crate::error::ValidationError;
use crate::ir::components::UniqueValuesFor;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator};
use crate::validator::engine::Engine;
use crate::validator::engine::focus_nodes_ops::FocusNodesOps;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::Arc;

/// The values of a node for each property, sorted, as N-Triples.
type Values = Vec<Vec<String>>;

/// The target nodes of a shape by their values.
pub(crate) type Owners = HashMap<Values, Owner>;

/// The target nodes that have the same values.
#[derive(Debug, PartialEq)]
pub(crate) enum Owner {
    One(String),
    Several,
}

impl<S: NeighsRDF + Debug> Validator<S> for UniqueValuesFor {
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
        let properties: Vec<S::IRI> = self.properties().iter().cloned().map(Into::into).collect();
        let owners = self.owners(&properties, shape, store, engine, shapes_graph)?;
        let report = Reporter::new(component, shape, maybe_path);
        let mut outcome = ValidationOutcome::new();
        for (focus, nodes) in value_nodes.iter() {
            let focus = Arc::new(S::term_as_object(focus)?);
            for node in nodes.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                let owner = values_of(store, node, &properties)?.and_then(|values| owners.get(&values));
                if owner.is_some_and(|owner| *owner != Owner::One(node.to_string())) {
                    let message = format!("Another target node has the same values as {node} for {self}");
                    outcome.push_violation(report.result(focus.clone(), None, message));
                } else {
                    outcome.push_evidence(report.evidence(focus.clone(), Some(S::term_as_object(node)?)));
                }
            }
        }
        Ok(outcome)
    }
}

impl UniqueValuesFor {
    /// The target nodes of `shape` by their values, which the engine keeps for the next value nodes.
    fn owners<S: NeighsRDF + Debug>(
        &self,
        properties: &[S::IRI],
        shape: &IRShape,
        store: &S,
        engine: &mut dyn Engine<S>,
        shapes_graph: &IRSchema,
    ) -> Result<Arc<Owners>, ValidationError> {
        let key = (shape.id().clone(), self.properties().to_vec());
        if let Some(owners) = engine.node_expr_state().owners.get(&key) {
            return Ok(owners.clone());
        }
        let tracker = engine.subgraph_tracker().cloned();
        if let Some(tracker) = &tracker {
            tracker.enter_shared();
        }
        let owners = read_owners(properties, shape, store, engine, shapes_graph);
        if let Some(tracker) = &tracker {
            tracker.exit(false);
        }
        let owners = Arc::new(owners?);
        engine.node_expr_state().owners.insert(key, owners.clone());
        Ok(owners)
    }
}

fn read_owners<S: NeighsRDF + Debug>(
    properties: &[S::IRI],
    shape: &IRShape,
    store: &S,
    engine: &mut dyn Engine<S>,
    shapes_graph: &IRSchema,
) -> Result<Owners, ValidationError> {
    let mut owners = Owners::new();
    for node in shape.focus_nodes(store, engine, shapes_graph)?.iter() {
        engine.check_stop()?;
        if let Some(values) = values_of(store, node, properties)? {
            owners
                .entry(values)
                .and_modify(|owner| *owner = Owner::Several)
                .or_insert_with(|| Owner::One(node.to_string()));
        }
    }
    Ok(owners)
}

/// The values of `node`, or `None` if it has none for any of `properties`.
fn values_of<S: NeighsRDF>(
    store: &S,
    node: &S::Term,
    properties: &[S::IRI],
) -> Result<Option<Values>, ValidationError> {
    if S::term_as_subject(node).is_err() {
        return Ok(None);
    }
    let mut all = Values::new();
    for property in properties {
        let mut values: Vec<_> = store
            .objects_for(node, property)?
            .iter()
            .map(ToString::to_string)
            .collect();
        values.sort_unstable();
        all.push(values);
    }
    Ok(all.iter().any(|values| !values.is_empty()).then_some(all))
}
