pub(crate) mod focus_nodes_ops;
mod native;
#[cfg(test)]
mod shape_class_test;
#[cfg(feature = "sparql-constraints")]
mod sparql;
#[cfg(test)]
mod stop_test;
mod validate;
mod value_nodes_ops;
#[cfg(test)]
mod values_test;
#[cfg(test)]
mod verdicts_test;

use crate::ir::{IRComponent, IRPropertyShape, IRSchema, IRShape, ShapeLabelIdx};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::error::ValidationError;
#[cfg(feature = "sparql-constraints")]
use crate::error::{IRError, NodeExprEvalError};
#[cfg(feature = "sparql-constraints")]
use crate::sparql::PreboundQuery;
use crate::types::ConstraintIdx;
use crate::validator::constraints::Owners;
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::ValidationOutcome;
use crate::validator::subgraph::SubgraphTracker;
use crate::validator::{EditionRules, Recursion, RecursionSemantics};
pub use native::NativeEngine;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::QueryRDF;
#[cfg(feature = "sparql-constraints")]
pub use sparql::SparqlEngine;
pub use validate::Validate;
pub(crate) use validate::active_focus_nodes;

/// Says that a validation has to end, see [`NativeEngine::with_stop`].
#[derive(Clone)]
pub struct Stop(Arc<dyn Fn() -> bool + Send + Sync>);

impl Stop {
    pub fn new(stop: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(stop))
    }

    /// An error if the validation has to end.
    pub(crate) fn check(&self) -> Result<(), ValidationError> {
        if (self.0)() {
            Err(ValidationError::Cancelled)
        } else {
            Ok(())
        }
    }
}

pub trait Engine<S: NeighsRDF>: Send {
    /// Pre-builds internal indexes from the data graph for faster target resolution
    ///
    /// This should be called **once** before the validation loop starts
    fn build_indexes(&mut self, _store: &S) -> Result<(), ValidationError> {
        Ok(())
    }

    /// Creates a new engine instance that shares pre-built indexes and cache.
    ///
    /// This is used by the parallel validator to cheaply spin up per-shape
    /// engines without rebuilding expensive indexes for every thread.
    fn fork(&self) -> Box<dyn Engine<S>>;

    fn evaluate(
        &mut self,
        store: &S,
        shape: &IRShape,
        component: &IRComponent,
        value_nodes: &ValueNodes<S>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError>;

    /// If s is a shape in a shapes graph SG and s has value t for sh:targetNode
    /// in SG then { t } is a target from any data graph for s in SG.
    fn target_node(&self, store: &S, node: &Object) -> Result<FocusNodes<S>, ValidationError>;

    fn target_class(&self, store: &S, class: &Object) -> Result<FocusNodes<S>, ValidationError>;

    fn target_subject_of(&self, store: &S, predicate: &IriS) -> Result<FocusNodes<S>, ValidationError>;

    fn target_object_of(&self, store: &S, predicate: &IriS) -> Result<FocusNodes<S>, ValidationError>;

    fn implicit_target_class(&self, store: &S, shape: &Object) -> Result<FocusNodes<S>, ValidationError>;

    fn path(&self, store: &S, shape: &IRPropertyShape, focus_node: &S::Term) -> Result<FocusNodes<S>, ValidationError> {
        let nodes = store.objects_for_shacl_path(focus_node, shape.path())?;

        Ok(FocusNodes::new(nodes))
    }

    fn record_validation(&mut self, node: Object, shape_idx: ShapeLabelIdx, outcome: ValidationOutcome);

    fn has_validated(&self, node: &Object, shape_idx: ShapeLabelIdx) -> bool;

    /// Returns the cached validation outcome for a given `(node, shape_idx)` pair, if any.
    ///
    /// Returns an owned [`ValidationOutcome`] so that implementations backed by concurrent
    /// data structures can return data without tying the lifetime to an internal lock guard.
    fn get_cached_outcome(&self, node: &Object, shape_idx: ShapeLabelIdx) -> Option<ValidationOutcome>;

    /// Whether a node conforms to a shape, if the engine knows that without validating it. It is asked
    /// only where nothing else counts, so not for a target or its property shapes.
    fn verdict(&mut self, _node: &Object, _shape_idx: ShapeLabelIdx) -> Option<bool> {
        None
    }

    /// Which fixpoint semantics to assume when a recursive shape reference
    /// (a cycle) is encountered during validation.
    fn recursion_semantics(&self) -> RecursionSemantics;

    /// The pairs of a node and a shape that this engine is validating, one inside of the other. A
    /// nested reference back to one of them is a cyclic (recursive) shape reference. Unlike the
    /// cache behind [`Self::has_validated`], this is never shared across forks.
    fn recursion(&mut self) -> &mut Recursion;

    /// This engine's own node expression state, never shared across forks.
    fn node_expr_state(&mut self) -> &mut NodeExprState;

    /// The values of the only variable that `query` projects, for the SPARQL node expressions, with
    /// each variable of `bindings` pre-bound to its term.
    #[cfg(feature = "sparql-constraints")]
    fn select_values(
        &mut self,
        _store: &S,
        _query: &PreboundQuery,
        _bindings: &[(&str, oxrdf::Term)],
        _shapes_graph: &IRSchema,
    ) -> Result<Vec<S::Term>, IRError> {
        Err(NodeExprEvalError::SparqlUnsupported.into())
    }

    /// What can end a validation early, `None` for an engine that always goes on.
    fn stop(&self) -> Option<&Stop> {
        None
    }

    /// An error if the validation has to end.
    fn check_stop(&self) -> Result<(), ValidationError> {
        self.stop().map_or(Ok(()), Stop::check)
    }

    /// What validating a shape keeps.
    fn retention(&self) -> Retention {
        Retention::default()
    }

    /// Sets [`Self::retention`], which an engine that does not keep it ignores.
    fn set_retention(&mut self, _retention: Retention) {}

    /// The rules to follow where the editions of SHACL disagree.
    fn edition_rules(&self) -> EditionRules {
        EditionRules::default()
    }

    /// Sets [`Self::edition_rules`], which an engine that does not keep them ignores.
    fn set_edition_rules(&mut self, _rules: EditionRules) {}

    /// Whether a focus node with the results of `outcome` conforms to the shape.
    fn conforms(&self, outcome: &ValidationOutcome) -> bool {
        self.edition_rules().disallows.conforms(outcome)
    }

    /// The tracker told which `(focus node, shape)` pair is being validated, to
    /// tell the valid and invalid subgraphs apart, if any.
    fn subgraph_tracker(&self) -> Option<&SubgraphTracker> {
        None
    }

    /// Sets [`Self::subgraph_tracker`], which an engine that does not keep it ignores.
    fn set_subgraph_tracker(&mut self, _tracker: Option<SubgraphTracker>) {}
}

/// What validating a shape keeps, which the processor sets from `ShaclConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// The most results and evidences that validating one shape may hold, `None` for no limit.
    pub max_results: Option<usize>,
    /// Whether validation keeps evidences, which only a report with evidences reads.
    pub store_evidences: bool,
}

impl Default for Retention {
    /// No limit, with evidences kept.
    fn default() -> Self {
        Self {
            max_results: None,
            store_evidences: true,
        }
    }
}

/// What evaluating node expressions and some constraints keeps for one validation run.
#[derive(Debug, Default)]
pub struct NodeExprState {
    /// Expressions evaluated for the current focus node.
    pub(crate) steps: usize,
    /// Expressions being evaluated inside one another, also through the shapes that they refer to.
    pub(crate) depth: usize,
    /// The nodes failing each `shnex:nodesMatching` shape, `None` while they are found.
    pub(crate) matching: HashMap<ShapeLabelIdx, Option<HashSet<Object>>>,
    /// Whether each shape, or constraint of a shape, whose `sh:deactivated` does not read the focus
    /// node is deactivated.
    pub(crate) deactivated: HashMap<(ShapeLabelIdx, Option<ConstraintIdx>), bool>,
    /// The target nodes of each shape with a property that has derived values, `None` while they are found.
    pub(crate) targets: HashMap<ShapeLabelIdx, Option<Arc<HashSet<Object>>>>,
    /// The shapes that the data graph names with `sh:shape`, once they are looked up.
    pub(crate) named_shapes: Option<Arc<HashSet<Object>>>,
    /// The target nodes of each shape by their values for the properties of a `sh:uniqueValuesFor`.
    pub(crate) owners: HashMap<(Object, Vec<IriS>), Arc<Owners>>,
}

#[cfg(feature = "sparql-constraints")]
fn select<S: QueryRDF>(store: &S, query: &str, index: &str) -> Result<HashSet<S::Term>, ValidationError> {
    let mut out = HashSet::new();

    let query = store
        .query_select(query)
        .map_err(ValidationError::select_query_error::<S>)?;

    for sol in query.iter() {
        if let Some(sol) = sol.find_solution(index) {
            out.insert(sol.to_owned());
        }
    }

    Ok(out)
}
