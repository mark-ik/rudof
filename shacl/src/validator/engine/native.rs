use crate::error::ValidationError;
use crate::ir::{IRComponent, IRSchema, IRShape, ShapeLabelIdx};
use crate::validator::cache::SharedTyping;
use crate::validator::constraints::{NativeValidator, ShaclComponent, ValidatorDeref};
use crate::validator::engine::{Engine, NodeExprState, Retention, Stop};
use crate::validator::index::ClassIndex;
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::ValidationOutcome;
use crate::validator::subgraph::SubgraphTracker;
use crate::validator::{EditionRules, Recursion, RecursionSemantics};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::{Object, Term, Triple};
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
use std::sync::Arc;

#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::BasicSparqlValidator;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::QueryRDF;

/// Tells whether a node conforms to a shape, `None` if that is not known.
type Verdicts<'v> = Box<dyn FnMut(&Object, ShapeLabelIdx) -> Option<bool> + Send + 'v>;

pub struct NativeEngine<'v> {
    /// Shared, thread-safe typing cache.
    cache: SharedTyping,
    /// Pre-built inverted index mapping classes to their instances and subclasses.
    class_index: Option<Arc<ClassIndex>>,
    /// Fixpoint semantics used to cut recursive shape references.
    recursion_semantics: RecursionSemantics,
    /// Per-engine, in-progress state — never shared across forks, unlike `cache`.
    recursion: Recursion,
    node_exprs: NodeExprState,
    retention: Retention,
    edition_rules: EditionRules,
    /// Shared across forks, as they validate parts of the same run.
    subgraph_tracker: Option<SubgraphTracker>,
    /// Never shared across forks.
    verdicts: Option<Verdicts<'v>>,
    /// Shared across forks, as they validate parts of the same run.
    stop: Option<Stop>,
}

impl<'v> NativeEngine<'v> {
    pub fn new(recursion_semantics: RecursionSemantics) -> Self {
        Self {
            cache: SharedTyping::new(),
            class_index: None,
            recursion_semantics,
            recursion: Recursion::default(),
            node_exprs: NodeExprState::default(),
            retention: Retention::default(),
            edition_rules: EditionRules::default(),
            subgraph_tracker: None,
            verdicts: None,
            stop: None,
        }
    }

    /// Takes over what the caller knows, instead of validating a node that another one refers to with
    /// `sh:node`, `sh:or` and the like. A node that is known to fail has no results of its own then,
    /// so the `sh:detail` of the other one lacks them.
    #[must_use]
    pub fn with_verdicts(mut self, verdicts: impl FnMut(&Object, ShapeLabelIdx) -> Option<bool> + Send + 'v) -> Self {
        self.verdicts = Some(Box::new(verdicts));
        self
    }

    /// Ends a validation with [`ValidationError::Cancelled`] as soon as `stop` is true. It is asked for
    /// each node that is validated and for each value node of a constraint, and by any thread that
    /// validates.
    #[must_use]
    pub fn with_stop(mut self, stop: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.stop = Some(Stop::new(stop));
        self
    }

    fn build_indexes_impl<RDF: NeighsRDF + Debug + 'static>(&mut self, store: &RDF) -> Result<(), ValidationError> {
        self.class_index = Some(Arc::new(ClassIndex::build(store)?));
        Ok(())
    }

    fn target_node_impl<RDF: NeighsRDF + Debug + 'static>(
        &self,
        node: &Object,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        let node: RDF::Term = node.clone().into();
        if node.is_blank_node() {
            Err(ValidationError::TargetNodeBNode)
        } else {
            Ok(FocusNodes::single(node.clone()))
        }
    }

    fn target_class_impl<RDF: NeighsRDF + Debug + 'static>(
        &self,
        store: &RDF,
        class: &Object,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        if let Some(index) = &self.class_index {
            let focus_nodes = index
                .shacl_instances_of(class)
                .into_iter()
                .map(|obj| -> RDF::Term { obj.clone().into() });
            return Ok(FocusNodes::from_iter(focus_nodes));
        }

        let cls: RDF::Term = class.clone().into();
        let focus_nodes = store
            .shacl_instances_of(&cls)
            .map_err(ValidationError::new_graph_error::<RDF>)?
            .map(|s| RDF::subject_as_term(&s));

        Ok(FocusNodes::from_iter(focus_nodes))
    }

    fn target_subject_of_impl<RDF: NeighsRDF + Debug + 'static>(
        &self,
        store: &RDF,
        predicate: &IriS,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        let pred: RDF::IRI = predicate.clone().into();
        let subjects = store
            .triples_with_predicate(&pred)
            .map_err(ValidationError::new_graph_error::<RDF>)?
            .map(Triple::into_subject)
            .map(Into::into);
        Ok(FocusNodes::from_iter(subjects))
    }

    fn target_object_of_impl<RDF: NeighsRDF + Debug + 'static>(
        &self,
        store: &RDF,
        predicate: &IriS,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        let pred: RDF::IRI = predicate.clone().into();
        let objects = store
            .triples_with_predicate(&pred)
            .map_err(ValidationError::new_graph_error::<RDF>)?
            .map(Triple::into_object);
        Ok(FocusNodes::from_iter(objects))
    }

    /// A shape that is also a class targets its SHACL instances, as
    /// `sh:targetClass` does.
    fn implicit_target_class_impl<RDF: NeighsRDF + Debug + 'static>(
        &self,
        store: &RDF,
        shape: &Object,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_class_impl(store, shape)
    }
}

#[cfg(not(feature = "sparql-constraints"))]
impl<RDF: NeighsRDF + Debug + 'static> Engine<RDF> for NativeEngine<'_> {
    fn build_indexes(&mut self, store: &RDF) -> Result<(), ValidationError> {
        self.build_indexes_impl(store)
    }

    fn fork(&self) -> Box<dyn Engine<RDF>> {
        Box::new(NativeEngine {
            cache: self.cache.clone(),
            class_index: self.class_index.clone(),
            recursion_semantics: self.recursion_semantics,
            recursion: Recursion::default(),
            node_exprs: NodeExprState::default(),
            retention: self.retention,
            edition_rules: self.edition_rules.clone(),
            subgraph_tracker: self.subgraph_tracker.clone(),
            verdicts: None,
            stop: self.stop.clone(),
        })
    }

    fn evaluate(
        &mut self,
        store: &RDF,
        shape: &IRShape,
        component: &IRComponent,
        value_nodes: &ValueNodes<RDF>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let shacl_component = ShaclComponent::new(component);
        let validator: &dyn NativeValidator<RDF> = shacl_component.deref();
        validator.validate_native(
            component,
            shape,
            store,
            self,
            value_nodes,
            source_shape,
            maybe_path,
            shapes_graph,
        )
    }

    fn target_node(&self, _: &RDF, node: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_node_impl(node)
    }

    fn target_class(&self, store: &RDF, class: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_class_impl(store, class)
    }

    fn target_subject_of(&self, store: &RDF, predicate: &IriS) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_subject_of_impl(store, predicate)
    }

    fn target_object_of(&self, store: &RDF, predicate: &IriS) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_object_of_impl(store, predicate)
    }

    fn implicit_target_class(&self, store: &RDF, shape: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.implicit_target_class_impl(store, shape)
    }

    fn record_validation(&mut self, node: Object, shape_idx: ShapeLabelIdx, outcome: ValidationOutcome) {
        self.cache.record(node, shape_idx, outcome);
    }

    fn has_validated(&self, node: &Object, shape_idx: ShapeLabelIdx) -> bool {
        self.cache.has_validated(node, shape_idx)
    }

    fn get_cached_outcome(&self, node: &Object, shape_idx: ShapeLabelIdx) -> Option<ValidationOutcome> {
        self.cache.get_outcome(node, shape_idx)
    }

    fn verdict(&mut self, node: &Object, shape_idx: ShapeLabelIdx) -> Option<bool> {
        self.verdicts.as_mut()?(node, shape_idx)
    }

    fn recursion_semantics(&self) -> RecursionSemantics {
        self.recursion_semantics
    }

    fn recursion(&mut self) -> &mut Recursion {
        &mut self.recursion
    }

    fn node_expr_state(&mut self) -> &mut NodeExprState {
        &mut self.node_exprs
    }

    fn edition_rules(&self) -> EditionRules {
        self.edition_rules.clone()
    }

    fn set_edition_rules(&mut self, rules: EditionRules) {
        self.edition_rules = rules;
    }

    fn stop(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    fn retention(&self) -> Retention {
        self.retention
    }

    fn set_retention(&mut self, retention: Retention) {
        self.retention = retention;
    }

    fn subgraph_tracker(&self) -> Option<&SubgraphTracker> {
        self.subgraph_tracker.as_ref()
    }

    fn set_subgraph_tracker(&mut self, tracker: Option<SubgraphTracker>) {
        self.subgraph_tracker = tracker;
    }
}

#[cfg(feature = "sparql-constraints")]
impl<RDF: NeighsRDF + QueryRDF + Debug + 'static> Engine<RDF> for NativeEngine<'_> {
    fn select_values(
        &mut self,
        store: &RDF,
        query: &crate::sparql::PreboundQuery,
        bindings: &[(&str, oxrdf::Term)],
        shapes_graph: &IRSchema,
    ) -> Result<Vec<RDF::Term>, crate::error::IRError> {
        query.values(bindings, store, self, shapes_graph)
    }

    fn build_indexes(&mut self, store: &RDF) -> Result<(), ValidationError> {
        self.build_indexes_impl(store)
    }

    fn fork(&self) -> Box<dyn Engine<RDF>> {
        Box::new(NativeEngine {
            cache: self.cache.clone(),
            class_index: self.class_index.clone(),
            recursion_semantics: self.recursion_semantics,
            recursion: Recursion::default(),
            node_exprs: NodeExprState::default(),
            retention: self.retention,
            edition_rules: self.edition_rules.clone(),
            subgraph_tracker: self.subgraph_tracker.clone(),
            verdicts: None,
            stop: self.stop.clone(),
        })
    }

    fn evaluate(
        &mut self,
        store: &RDF,
        shape: &IRShape,
        component: &IRComponent,
        value_nodes: &ValueNodes<RDF>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        if let IRComponent::BasicSparql(basic_sparql) = component {
            return basic_sparql.validate_sparql(
                component,
                shape,
                store,
                self,
                value_nodes,
                source_shape,
                maybe_path,
                shapes_graph,
            );
        }

        let shacl_component = ShaclComponent::new(component);
        let validator: &dyn NativeValidator<RDF> = shacl_component.deref();
        validator.validate_native(
            component,
            shape,
            store,
            self,
            value_nodes,
            source_shape,
            maybe_path,
            shapes_graph,
        )
    }

    fn target_node(&self, _: &RDF, node: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_node_impl(node)
    }

    fn target_class(&self, store: &RDF, class: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_class_impl(store, class)
    }

    fn target_subject_of(&self, store: &RDF, predicate: &IriS) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_subject_of_impl(store, predicate)
    }

    fn target_object_of(&self, store: &RDF, predicate: &IriS) -> Result<FocusNodes<RDF>, ValidationError> {
        self.target_object_of_impl(store, predicate)
    }

    fn implicit_target_class(&self, store: &RDF, shape: &Object) -> Result<FocusNodes<RDF>, ValidationError> {
        self.implicit_target_class_impl(store, shape)
    }

    fn record_validation(&mut self, node: Object, shape_idx: ShapeLabelIdx, outcome: ValidationOutcome) {
        self.cache.record(node, shape_idx, outcome);
    }

    fn has_validated(&self, node: &Object, shape_idx: ShapeLabelIdx) -> bool {
        self.cache.has_validated(node, shape_idx)
    }

    fn get_cached_outcome(&self, node: &Object, shape_idx: ShapeLabelIdx) -> Option<ValidationOutcome> {
        self.cache.get_outcome(node, shape_idx)
    }

    fn verdict(&mut self, node: &Object, shape_idx: ShapeLabelIdx) -> Option<bool> {
        self.verdicts.as_mut()?(node, shape_idx)
    }

    fn recursion_semantics(&self) -> RecursionSemantics {
        self.recursion_semantics
    }

    fn recursion(&mut self) -> &mut Recursion {
        &mut self.recursion
    }

    fn node_expr_state(&mut self) -> &mut NodeExprState {
        &mut self.node_exprs
    }

    fn edition_rules(&self) -> EditionRules {
        self.edition_rules.clone()
    }

    fn set_edition_rules(&mut self, rules: EditionRules) {
        self.edition_rules = rules;
    }

    fn stop(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    fn retention(&self) -> Retention {
        self.retention
    }

    fn set_retention(&mut self, retention: Retention) {
        self.retention = retention;
    }

    fn subgraph_tracker(&self) -> Option<&SubgraphTracker> {
        self.subgraph_tracker.as_ref()
    }

    fn set_subgraph_tracker(&mut self, tracker: Option<SubgraphTracker>) {
        self.subgraph_tracker = tracker;
    }
}

impl Default for NativeEngine<'_> {
    fn default() -> Self {
        Self::new(RecursionSemantics::default())
    }
}
