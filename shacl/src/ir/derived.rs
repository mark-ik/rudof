//! The values that property shapes derive for their property, with `sh:values` and `sh:defaultValue`.

use crate::error::{IRError, NodeExprEvalError};
use crate::ir::{IRNodeExpr, IRPropertyShape, IRSchema, IRShape, Scope, ShapeLabelIdx};
use crate::validator::engine::focus_nodes_ops::FocusNodesOps;
use crate::validator::engine::{Engine, active_focus_nodes};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Debug;
use std::sync::Arc;

/// The property shapes that derive values, by the property that is their path.
#[derive(Debug, Clone, Default)]
pub(crate) struct Derivations(HashMap<IriS, Vec<Derivation>>);

#[derive(Debug, Clone)]
struct Derivation {
    property_shape: ShapeLabelIdx,
    /// The property shape and the shapes that have it as a `sh:property`, whose targets are the
    /// focus nodes it derives values for.
    targeted_by: Vec<ShapeLabelIdx>,
}

impl Derivations {
    pub(crate) fn of(shapes: &HashMap<ShapeLabelIdx, IRShape>) -> Self {
        // Sorted, so that the values do not come in an order that changes with each run
        let shapes: BTreeMap<_, _> = shapes.iter().collect();
        let mut derivations: HashMap<IriS, Vec<Derivation>> = HashMap::new();
        for (idx, shape) in &shapes {
            let IRShape::PropertyShape(property_shape) = shape else {
                continue;
            };
            let derives = property_shape.values().or(property_shape.default_value()).is_some();
            if let (true, SHACLPath::Predicate { pred }) = (derives, property_shape.path()) {
                let owners = shapes.iter().filter(|(_, shape)| shape.property_shapes().contains(idx));
                let targeted_by = std::iter::once(**idx).chain(owners.map(|(idx, _)| **idx));
                derivations.entry(pred.clone()).or_default().push(Derivation {
                    property_shape: **idx,
                    targeted_by: targeted_by.collect(),
                });
            }
        }
        Self(derivations)
    }
}

/// Adds to `values`, those of `property` for `node` in the data graph, the ones that the active
/// property shapes derive with `node` as a focus node.
pub(crate) fn add_derived_values<Rdf: NeighsRDF + Debug>(
    property: &IriS,
    node: &Rdf::Term,
    values: &mut Vec<Rdf::Term>,
    store: &Rdf,
    runner: &mut dyn Engine<Rdf>,
    ir: &IRSchema,
) -> Result<(), IRError> {
    let Some(derivations) = ir.derivations().0.get(property) else {
        return Ok(());
    };
    let object = Rdf::term_as_object(node)?;
    let mut shapes = Vec::new();
    for derivation in derivations {
        let idx = derivation.property_shape;
        let IRShape::PropertyShape(shape) = ir.get_shape_from_idx_e(&idx)? else {
            continue;
        };
        let mut is_target = false;
        for owner in &derivation.targeted_by {
            is_target = is_target || targets(*owner, store, runner, ir)?.contains(&object);
        }
        let deactivated = shape.deactivated().map_or(&[][..], std::slice::from_ref);
        let mut focus = std::iter::once(node).filter(|_| is_target);
        if !active_focus_nodes(deactivated, Some((idx, None)), store, runner, &mut focus, ir)?.is_empty() {
            shapes.push(shape);
        }
    }

    let mut derive = |expr: fn(&IRPropertyShape) -> Option<&IRNodeExpr>, values: &mut Vec<Rdf::Term>| {
        for expr in shapes.iter().filter_map(|shape| expr(shape)) {
            values.extend(expr.evaluate(store, Some(node), &Scope::default(), runner, ir)?);
        }
        Ok::<_, IRError>(())
    };
    derive(IRPropertyShape::values, values)?;
    if values.is_empty() {
        derive(IRPropertyShape::default_value, values)?;
    }
    let mut seen = HashSet::new();
    values.retain(|value| seen.insert(value.clone()));
    Ok(())
}

/// The target nodes of the shape at `idx`, which are looked up once.
fn targets<Rdf: NeighsRDF + Debug>(
    idx: ShapeLabelIdx,
    store: &Rdf,
    runner: &mut dyn Engine<Rdf>,
    ir: &IRSchema,
) -> Result<Arc<HashSet<Object>>, IRError> {
    let shape = ir.get_shape_from_idx_e(&idx)?;
    match runner.node_expr_state().targets.get(&idx) {
        Some(Some(targets)) => return Ok(targets.clone()),
        Some(None) => return Err(NodeExprEvalError::CyclicTargets(shape.id().to_string()).into()),
        None => {},
    }

    // The expression of a target counts its own steps
    let outer_steps = runner.node_expr_state().steps;
    runner.node_expr_state().targets.insert(idx, None);
    let targets = shape
        .focus_nodes(store, runner, ir)
        .map_err(IRError::from)
        .and_then(|nodes| {
            let nodes = nodes.iter().map(|node| Ok(Rdf::term_as_object(node)?));
            Ok(Arc::new(nodes.collect::<Result<HashSet<_>, IRError>>()?))
        });
    let state = runner.node_expr_state();
    state.steps = outer_steps;
    match &targets {
        Ok(targets) => state.targets.insert(idx, Some(targets.clone())),
        // Left as `None`, the entry would make a later evaluation report a cycle
        Err(_) => state.targets.remove(&idx),
    };
    targets
}
