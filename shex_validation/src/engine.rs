use crate::Matched;
use crate::Reason;
use crate::Reasons;
use crate::ValidatorConfig;
use crate::ValidatorErrors;
use crate::atom;
use crate::extended::{Extended, Given};
use crate::no_match_reason::{ConstraintRef, NoMatchReason};
use crate::ref_typing::RefTyping;
use crate::typing::{ObservableTyping, Typing, ValidationResult};
use crate::validator_error::*;
use either::Either;
use indexmap::IndexSet;
use itertools::Itertools;
// use prefixmap::PrefixMap;
use rbe::{Component, Pending, RbeError};
use rudof_iri::iri;
use rudof_rdf::rdf_core::{
    NeighsRDF,
    query::QueryRDF,
    term::{BlankNode, Iri as _, Object},
};
use shex_ast::Expr;
use shex_ast::Node;
use shex_ast::Pred;
use shex_ast::ShapeLabelIdx;
use shex_ast::ir::external_resolver::{DispatchOutcome, ExternalResolveCtx};
use shex_ast::ir::preds::Preds;
use shex_ast::ir::schema_ir::SchemaIR;
use shex_ast::ir::semantic_action_context::SemanticActionContext;
use shex_ast::ir::semantic_actions_registry::SemanticActionsRegistry;
use shex_ast::ir::shape::Shape;
use shex_ast::ir::shape_expr::ShapeExpr;
use std::cell::Cell;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex};
use tracing::debug;
use tracing::trace;

type Result<T> = std::result::Result<T, ValidatorError>;
type Atom = atom::Atom<(Node, ShapeLabelIdx)>;
type NegAtom = (Node, ShapeLabelIdx);
type PosAtom = (Node, ShapeLabelIdx);
pub(crate) type Neighs = (Vec<(Pred, Node)>, Vec<Pred>);

/// The errors of a referenced pair as they are embedded in the referrer's errors
/// (see [`ValidatorError::without_nested_references`]).
pub(crate) fn without_nested_references(errors: Vec<ValidatorError>) -> Vec<ValidatorError> {
    errors.iter().map(ValidatorError::without_nested_references).collect()
}

#[derive(Debug, Clone)]
pub struct Engine {
    checked: IndexSet<Atom>,
    pending: IndexSet<Atom>,
    config: ValidatorConfig,
    step_counter: usize,
    reasons: HashMap<PosAtom, Vec<Reason>>,
    errors: HashMap<NegAtom, Vec<ValidatorError>>,
    typing: ObservableTyping,
    /// Hypotheses (pairs with an assumed result because they are being proved up
    /// the stack, see [`assumed`]) that the result being proved has used so far.
    hyp_deps: HashSet<PosAtom>,
    /// Results as [`assumed`] that used hypotheses, with the hypotheses they used. They
    /// are reused while those hypotheses are still assumed, and committed to
    /// `typing` when the outermost proof ends (see `commit_provisional`).
    provisional: HashMap<PosAtom, (ValidationResult, HashSet<PosAtom>)>,
    /// The distinct triples read, kept only when an invalid sink is installed
    /// (see `record_read`). Behind a mutex because reads happen through `&self`.
    read_log: Arc<Mutex<IndexSet<oxrdf::Triple>>>,
}

impl Engine {
    pub fn new(config: &ValidatorConfig) -> Engine {
        Engine {
            checked: IndexSet::new(),
            pending: IndexSet::new(),
            config: config.clone(),
            step_counter: 0,
            reasons: HashMap::new(),
            errors: HashMap::new(),
            typing: ObservableTyping::new(config.typing_observer()),
            hyp_deps: HashSet::new(),
            provisional: HashMap::new(),
            read_log: Arc::default(),
        }
    }

    pub fn reset(&mut self) {
        let config = self.config.clone();
        *self = Engine::new(&config);
    }

    /// Says why `node` conforms to the shape at `idx`, or why not. It is found out only once, and so is what
    /// other nodes and shapes add to it. In contrast to the results of a [`crate::Validator`], nothing is
    /// written as text.
    pub fn check<R>(&mut self, node: &Node, idx: &ShapeLabelIdx, schema: &SchemaIR, rdf: &R) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        if !self.check_start_acts(schema)? {
            return fail(ValidatorError::StartActFailed {
                node: Box::new(node.clone()),
                idx: *idx,
            });
        }
        self.prove(node, idx, &mut Vec::new(), schema, rdf)
    }

    /// The error of a check that has to end now.
    pub(crate) fn stopped(node: &Node, idx: &ShapeLabelIdx) -> ValidatorError {
        ValidatorError::Cancelled {
            node: Box::new(node.clone()),
            idx: *idx,
        }
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.config.is_stopped()
    }

    /// Whether to stop. It isn't asked again after a yes, as a clock may not say it twice.
    pub(crate) fn until_stopped<'a>(&'a self, stopped: &'a Cell<bool>) -> impl Fn() -> bool + 'a {
        move || {
            stopped.set(stopped.get() || self.is_stopped());
            stopped.get()
        }
    }

    pub(crate) fn validate_pending<R>(&mut self, rdf: &R, schema: &SchemaIR) -> Result<()>
    where
        R: NeighsRDF + QueryRDF,
    {
        self.prefetch_pending(rdf, schema);
        while let Some(atom) = self.pop_pending() {
            match atom.clone() {
                Atom::Pos((node, idx)) => {
                    if !self.check_start_acts(schema)? {
                        self.add_checked_neg(
                            atom.clone(),
                            vec![ValidatorError::StartActFailed {
                                node: Box::new(node.clone()),
                                idx,
                            }],
                        );
                        // We can abort validation if start actions failed
                        continue;
                    }
                    let mut hyp = Vec::new();
                    match self.prove(&node, &idx, &mut hyp, schema, rdf) {
                        Ok(Either::Right(reasons)) => {
                            self.add_checked_pos(atom, reasons);
                        },
                        Ok(Either::Left(errors)) => {
                            self.add_checked_neg(atom, errors);
                        },
                        Err(ValidatorError::Cancelled { .. }) => {
                            // Validation was interrupted: stop here and let the
                            // caller see whatever was already proved. The
                            // in-flight pair goes back to `pending` so it's
                            // reported as `Pending` rather than lost.
                            debug!(
                                pending = self.pending.len() + 1,
                                "ShEx validation cancelled; returning partial results"
                            );
                            self.pending.insert(atom);
                            break;
                        },
                        Err(e) => return Err(e),
                    }
                },
                Atom::Neg((node, idx)) => {
                    todo!("Handle the case where we have a pending negative atom. Node: {node}, shape idx: {idx}")
                },
            }
        }
        self.record_valid()
    }

    /// Lets `rdf` fetch ahead of time the outgoing arcs the pending atoms are
    /// about to be checked for (see [`NeighsRDF::prefetch_outgoing_arcs`]):
    /// against a SPARQL endpoint, this turns one request per node of a
    /// shapemap into one per batch of nodes. Grouped by shape, since the
    /// predicates to fetch depend on it. Best effort: a failure is only
    /// logged, as each node's own lookup will ask again.
    fn prefetch_pending<R>(&self, rdf: &R, schema: &SchemaIR)
    where
        R: NeighsRDF,
    {
        let mut subjects_by_shape: HashMap<ShapeLabelIdx, Vec<R::Subject>> = HashMap::new();
        for atom in &self.pending {
            if let Atom::Pos((node, idx)) = atom
                && let Ok(subject) = R::term_as_subject(&self.get_rdf_node(node, rdf))
            {
                subjects_by_shape.entry(*idx).or_default().push(subject);
            }
        }
        for (idx, subjects) in subjects_by_shape {
            if subjects.len() < 2 {
                continue;
            }
            let preds: Vec<R::IRI> = schema
                .get_preds_extends(&idx)
                .into_iter()
                .filter(Pred::is_direct)
                .map(|pred| pred.iri().clone().into())
                .collect();
            if let Err(error) = rdf.prefetch_outgoing_arcs(&subjects, &preds) {
                debug!(%error, "prefetching the arcs of pending nodes failed");
            }
        }
    }

    pub(crate) fn add_checked_pos(&mut self, atom: Atom, reasons: Vec<Reason>) {
        let new_atom = atom.clone();
        match atom {
            Atom::Pos(positive_atom) => {
                self.checked.insert(new_atom);
                self.add_reasons(positive_atom, reasons)
            },
            Atom::Neg(negative_atom) => {
                todo!("Handle the case where we have a checked negative atom {negative_atom:?}")
            },
        }
    }

    pub(crate) fn add_checked_neg(&mut self, atom: Atom, errors: Vec<ValidatorError>) {
        match atom.clone() {
            Atom::Neg(na) => {
                self.checked.insert(atom);
                self.add_errors(na, errors)
            },
            Atom::Pos(na) => {
                self.checked.insert(atom.negated());
                self.add_errors(na, errors)
            },
        }
    }

    pub(crate) fn checked(&self) -> IndexSet<Atom> {
        self.checked.clone()
    }

    fn add_reasons(&mut self, pa: PosAtom, rs: Vec<Reason>) {
        match self.reasons.entry(pa) {
            Entry::Occupied(mut vs) => vs.get_mut().extend(rs),
            Entry::Vacant(vac) => {
                vac.insert(rs);
            },
        }
    }

    fn add_errors(&mut self, na: NegAtom, es: Vec<ValidatorError>) {
        match self.errors.entry(na) {
            Entry::Occupied(mut vs) => vs.get_mut().extend(es),
            Entry::Vacant(vac) => {
                vac.insert(es);
            },
        }
    }

    pub(crate) fn pending(&self) -> IndexSet<Atom> {
        self.pending.clone()
    }

    pub fn set_max_steps(&mut self, max_steps: usize) {
        self.config = std::mem::take(&mut self.config).with_max_steps(max_steps.into());
    }

    pub fn new_step(&mut self) {
        self.step_counter += 1;
    }

    pub fn add_ok(&mut self, n: Node, s: ShapeLabelIdx) {
        let pa = (n, s);
        self.checked.insert(Atom::pos(&pa));
    }

    // TODO: We may remove this method
    fn _add_failed(&mut self, n: Node, s: ShapeLabelIdx, err: ValidatorError) {
        let atom = (n, s);
        self.checked.insert(Atom::neg(&atom));
        match self.errors.entry(atom) {
            Entry::Occupied(mut es) => es.get_mut().push(err),
            Entry::Vacant(vacant) => {
                vacant.insert(vec![err]);
            },
        }
    }

    pub fn more_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn add_pending(&mut self, n: Node, s: ShapeLabelIdx) {
        let pos_atom = (n, s);
        self.pending.insert(Atom::pos(&pos_atom));
    }

    pub fn pop_pending(&mut self) -> Option<Atom> {
        self.pending.pop()
    }

    pub fn steps(&self) -> usize {
        self.step_counter
    }

    pub fn max_steps(&self) -> Option<usize> {
        self.config.max_steps()
    }

    pub(crate) fn find_errors(&self, na: &NegAtom) -> Vec<ValidatorError> {
        match self.errors.get(na) {
            Some(vs) => vs.to_vec(),
            None => Vec::new(),
        }
    }

    pub(crate) fn find_reasons(&self, pa: &PosAtom) -> Vec<Reason> {
        match self.reasons.get(pa) {
            Some(vs) => vs.to_vec(),
            None => Vec::new(),
        }
    }

    /// Returns the set of pairs `(node, shape_idx)` that are dependencies of `node@idx`,
    /// i.e. all pairs `(node1, idx1)` such that:
    /// - `node1@idx1` is a direct reference in the shape expression of `idx`, or
    /// - there is a triple constraint `(pred, ref)` in the shape expression of `idx` and
    ///   the neighbours of `node` are `(pred, node1)`
    pub(crate) fn dep<R>(
        &self,
        node: &Node,
        idx: &ShapeLabelIdx,
        schema: &SchemaIR,
        rdf: &R,
    ) -> Result<HashSet<(Node, ShapeLabelIdx)>>
    where
        R: QueryRDF + NeighsRDF,
    {
        if let Some(info) = schema.find_shape_idx(idx) {
            let se = info.expr();
            let mut dep = HashSet::new();

            // Search all direct references of the shape expression
            for idx in se.direct_references().iter() {
                dep.insert((node.clone(), *idx));
            }

            // Search all pairs `(node1, idx1)` in the shape expr referenced by `idx` such that there is a triple constraint `(pred, ref)`
            // and the neighbours of `node` are `(pred, node1)`
            let references = se.references(schema);
            // trace!("References in shape expr: {:?}", references);
            let preds = references.keys().cloned().collect::<Vec<_>>();
            let (neighs, _) = self.neighs(node, preds, rdf)?;
            for (pred, neigh_node) in neighs {
                if let Some(idx_list) = references.get(&pred) {
                    for idx in idx_list {
                        dep.insert((neigh_node.clone(), *idx));
                    }
                } else {
                    /*debug!("No references found for predicate {pred}");*/
                }
            }
            /*trace!(
                "Dependencies of {node}@{idx} are: [{}]",
                dep.iter().map(|(n, i)| format!("{n}@{i}")).join(", ")
            );*/
            Ok(dep)
        } else {
            Err(ValidatorError::ShapeExprNotFound { idx: *idx })
        }
    }

    // Implements algorithm presented in page 14 of this paper:
    // https://labra.weso.es/publication/2017_semantics-validation-shapes-schemas/
    //
    // Memoized: results are cached in `self.typing` and reused across recursive
    // calls, so a `(node, shape)` pair reachable from several sibling branches is
    // proved once instead of once per path.
    pub(crate) fn prove<R>(
        &mut self,
        node: &Node,
        label: &ShapeLabelIdx,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
        schema: &SchemaIR,
        rdf: &R,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        let key = (node.clone(), *label);
        if let Some(cached) = self.typing.get(&key) {
            return Ok(cached.clone());
        }
        if let Some(conforms) = self.config.verdict(node, label) {
            let known = if conforms {
                Either::Right(Vec::new())
            } else {
                Either::Left(Vec::new())
            };
            return Ok(known);
        }
        if let Some((result, deps)) = self.provisional.get(&key)
            && deps.iter().all(|d| hyp.contains(d))
        {
            let result = result.clone();
            self.hyp_deps.extend(deps.iter().cloned());
            return Ok(result);
        }

        self.new_step();
        if self.config.is_stopped() {
            return Err(Self::stopped(node, label));
        }
        if let Some(max_steps) = self.max_steps() {
            // Validating a heavily-connected node (e.g. a real-world entity on
            // a live SPARQL endpoint) can take many steps with nothing printed
            // in the meantime. Surface periodic progress at `debug` level —
            // quiet by default, opt in with `RUST_LOG=debug` or (inside the
            // shell, without restarting) `config set logging.level debug`.
            const PROGRESS_EVERY: usize = 20;
            if self.steps().is_multiple_of(PROGRESS_EVERY) {
                debug!(steps = self.steps(), max_steps, "ShEx validation in progress...");
            }
            if self.steps() > max_steps {
                return Err(ValidatorError::MaxStepsExceeded {
                    node: Box::new(node.clone()),
                    idx: *label,
                    max_steps,
                });
            }
        }

        let saved_hyp_deps = std::mem::take(&mut self.hyp_deps);

        hyp.push(key.clone());
        let mut typing = RefTyping::new();
        // AND/OR/NOT and references are checked lazily by `check_node_connective`,
        // proving each component only when it's needed: proving every dependency
        // up front would also follow (and, on an endpoint, query) the branches of an
        // OR that already passed.
        let lazy = schema
            .find_shape_idx(label)
            .is_some_and(|info| is_connective(info.expr()));
        if !lazy {
            let hyp_as_set: HashSet<(Node, ShapeLabelIdx)> =
                hyp.iter().map(|(n, l)| (n.clone(), *l)).collect::<HashSet<_>>();
            let candidates = self.dep(node, label, schema, rdf)?;

            self.hyp_deps
                .extend(candidates.iter().filter(|c| hyp_as_set.contains(*c)).cloned());

            // In a fixed order: the order decides how deep the proof goes before it
            // meets a hypothesis, so iterating the set would make the recursion depth
            // (and whether `max_steps` is hit) change from one run to the next.
            let mut cleaned_candidates: Vec<_> = candidates.difference(&hyp_as_set).cloned().collect();
            cleaned_candidates.sort();
            for (n1, l1) in cleaned_candidates {
                match prove_deeper(|| self.prove(&n1, &l1, hyp, schema, rdf))? {
                    Either::Right(_reasons) => {
                        typing.insert_passed(n1.clone(), l1);
                    },
                    Either::Left(errors) => {
                        typing.insert_failed(n1.clone(), l1, errors);
                    },
                }
            }
            for (n, l) in hyp_as_set.into_iter() {
                match assumed(&l, schema) {
                    Either::Right(_) => typing.insert_passed(n, l),
                    Either::Left(errors) => typing.insert_failed(n, l, errors),
                }
            }
        }
        let result = self.check_node_idx(node, label, schema, rdf, &typing, hyp)?;
        hyp.pop();

        let mut used = std::mem::replace(&mut self.hyp_deps, saved_hyp_deps);
        used.remove(&key);
        // A failure found while assuming the hypotheses also holds without them
        // (validation is monotone; negation is stratified), so it is final. A
        // success that used hypotheses is provisional until they are settled.
        // It is the other way round for a negated pair.
        if used.is_empty() || result.is_right() != assumed(label, schema).is_right() {
            self.typing.insert(key, result.clone());
        } else {
            self.provisional.insert(key, (result.clone(), used.clone()));
            self.hyp_deps.extend(used);
        }
        if hyp.is_empty() {
            self.commit_provisional(schema);
        }

        Ok(result)
    }

    /// Settles the provisional results once the outermost proof is done: the
    /// largest set of them whose hypotheses all have the result that was assumed
    /// (in the set or already in the typing) is consistent, so it belongs to the
    /// greatest fixpoint and is kept. The rest depended on a pair with another
    /// result and will be proved again if asked for.
    fn commit_provisional(&mut self, schema: &SchemaIR) {
        let as_assumed =
            |pair: &PosAtom, result: &ValidationResult| result.is_right() == assumed(&pair.1, schema).is_right();
        let mut kept: HashSet<PosAtom> = self.provisional.keys().cloned().collect();
        loop {
            let dropped: Vec<PosAtom> = kept
                .iter()
                .filter(|k| {
                    !self.provisional[*k]
                        .1
                        .iter()
                        .all(|d| kept.contains(d) || self.typing.get(d).is_some_and(|it| as_assumed(d, it)))
                })
                .cloned()
                .collect();
            if dropped.is_empty() {
                break;
            }
            for k in dropped {
                kept.remove(&k);
            }
        }
        for (key, (result, _)) in std::mem::take(&mut self.provisional) {
            if kept.contains(&key) {
                self.typing.insert(key, result);
            }
        }
    }

    pub(crate) fn check_node_idx<R>(
        &mut self,
        node: &Node,
        idx: &ShapeLabelIdx,
        schema: &SchemaIR,
        rdf: &R,
        typing: &RefTyping,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        /*trace!(
            "Checking {node}@{idx}, typing: [{}]",
            typing.iter().map(|(n, l)| format!("{n}@{l}")).join(", ")
        );*/
        if let Some(info) = schema.find_shape_idx(idx) {
            if schema.is_abstract(idx) {
                let children = schema.children(idx);
                if children.is_empty() {
                    // A node only conforms to an abstract shape through one of its
                    // descendants, so with none it simply doesn't conform: report a
                    // nonconformant result rather than aborting validation.
                    return fail(ValidatorError::AbstractShapeNoDescendants { idx: *idx });
                }
                // Each descendant gets its own prove call so it builds a fresh typing
                // with all the dependencies it actually needs (RESTRICTS semantics).
                let descendants_result = self.check_descendants(node, idx, children, schema, rdf, hyp)?;
                if descendants_result.is_right() {
                    Ok(descendants_result)
                } else {
                    // Indicate that the main shape and its descendants failed
                    Ok(Either::Left(vec![ValidatorError::AbstractShapeError {
                        idx: *idx,
                        node: Box::new(node.clone()),
                        errors: ValidatorErrors::new(descendants_result.left().unwrap().to_vec()),
                    }]))
                }
            } else {
                let se = info.expr();
                let result = if is_connective(se) {
                    self.check_node_connective(node, se, schema, rdf, hyp)?
                } else {
                    self.check_node_shape_expr(idx, node, se, schema, rdf, typing)?
                };
                /*tracing::debug!(
                    "Result of {node}@{idx} is: {}",
                    show_result(
                        &result,
                        &rdf.prefixmap().unwrap_or_default(),
                        schema,
                        self.config.width()
                    )?,
                );*/
                if result.is_right() {
                    Ok(result)
                } else {
                    let children = schema.children(idx);
                    if children.is_empty() {
                        return Ok(result);
                    }
                    // Each descendant gets its own prove call so it builds a fresh typing
                    // with all the dependencies it actually needs (RESTRICTS semantics).
                    let descendants_result = self.check_descendants(node, idx, children, schema, rdf, hyp)?;
                    if descendants_result.is_right() {
                        Ok(descendants_result)
                    } else {
                        // Indicate that the main shape and its descendants failed
                        let errors_descendants = descendants_result.left().unwrap();
                        let errors_result = result.left().unwrap();
                        let all_errors = errors_result
                            .iter()
                            .cloned()
                            .chain(errors_descendants.iter().cloned())
                            .collect::<Vec<_>>();
                        Ok(Either::Left(all_errors))
                    }
                }
            }
        } else {
            Err(ValidatorError::ShapeExprNotFound { idx: *idx })
        }
    }

    /// Checks the shapes that extend `idx` directly. The proof of each of them goes on to those that extend it: with
    /// all descendants here, a chain of n shapes would have 2^n errors.
    fn check_descendants<R>(
        &mut self,
        node: &Node,
        idx: &ShapeLabelIdx,
        children: Vec<ShapeLabelIdx>,
        schema: &SchemaIR,
        rdf: &R,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        let mut errors_collection = Vec::new();
        'children: for child in children {
            let mut reasons = Vec::new();
            for desc in std::iter::once(child).chain(schema.besides(&child)) {
                // Use prove (not check_node_idx) so each descendant builds its own complete
                // typing from its own dependency set.  This implements the ShEx RESTRICTS
                // property: if the node conforms to a descendant, it conforms to the ancestor.
                match self.prove_or_assume(node, &desc, hyp, schema, rdf)? {
                    Either::Left(errors) => {
                        trace!(
                            "Descendant {desc} failed for node {node}\nErrors: {}",
                            errors.iter().map(|err| format!("{err}")).join(", "),
                        );
                        errors_collection.push(ValidatorError::DescendantShapeError {
                            current: *idx,
                            desc,
                            node: Box::new(node.clone()),
                            errors: ValidatorErrors::new(errors),
                        });
                        continue 'children;
                    },
                    Either::Right(more) => reasons.extend(more),
                }
            }
            return Ok(Either::Right(vec![Reason::DescendantShape {
                node: node.clone(),
                shape: *idx,
                reasons: Reasons::new(reasons),
            }]));
        }
        Ok(Either::Left(vec![ValidatorError::DescendantsShapeError {
            idx: *idx,
            node: Box::new(node.clone()),
            errors: ValidatorErrors::new(errors_collection),
        }]))
    }

    /// Checks `node` against an AND/OR/NOT or a reference (see [`is_connective`]),
    /// proving each component on demand: an OR stops at the first branch that
    /// passes and an AND at the first that fails, so the neighbourhood the other
    /// components would need is never fetched. Components that need no data
    /// (node constraints) or are already proved are tried first.
    fn check_node_connective<R>(
        &mut self,
        node: &Node,
        se: &ShapeExpr,
        schema: &SchemaIR,
        rdf: &R,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        match se {
            ShapeExpr::ShapeAnd { exprs } => {
                let mut reasons_collection = Vec::new();
                for (_, e) in self.cheapest_first(node, exprs, schema) {
                    match self.prove_component(node, &e, hyp, schema, rdf)? {
                        Either::Left(errors) => {
                            return Ok(Either::Left(vec![ValidatorError::ShapeAndError {
                                shape_expr: e,
                                node: Box::new(node.clone()),
                                errors: ValidatorErrors::new(errors),
                            }]));
                        },
                        Either::Right(reasons) => reasons_collection.push(reasons),
                    }
                }
                Ok(Either::Right(vec![Reason::ShapeAnd {
                    node: node.clone(),
                    se: Box::new(se.clone()),
                    reasons: reasons_collection,
                }]))
            },
            ShapeExpr::ShapeOr { exprs } => {
                let mut errors_collection = Vec::new();
                for (pos, e) in self.cheapest_first(node, exprs, schema) {
                    match self.prove_component(node, &e, hyp, schema, rdf)? {
                        Either::Left(errors) => errors_collection.push((pos, e, ValidatorErrors::new(errors))),
                        Either::Right(reasons) => {
                            return Ok(Either::Right(vec![Reason::ShapeOr {
                                shape_expr: e,
                                node: node.clone(),
                                reasons: Reasons::new(reasons),
                            }]));
                        },
                    }
                }
                // All branches failed: report them in the order of the schema
                errors_collection.sort_by_key(|(pos, _, _)| *pos);
                Ok(Either::Left(vec![ValidatorError::ShapeOrError {
                    shape_expr: Box::new(se.clone()),
                    node: Box::new(node.clone()),
                    errors: errors_collection.into_iter().map(|(_, e, errs)| (e, errs)).collect(),
                }]))
            },
            ShapeExpr::ShapeNot { expr } => match self.prove_component(node, expr, hyp, schema, rdf)? {
                Either::Left(errors) => Ok(Either::Right(vec![Reason::ShapeNot {
                    node: node.clone(),
                    shape_expr: se.clone(),
                    errors_evidences: ValidatorErrors::new(errors),
                }])),
                Either::Right(reasons) => Ok(Either::Left(vec![ValidatorError::ShapeNotError {
                    node: Box::new(node.clone()),
                    shape_expr: Box::new(se.clone()),
                    reasons: Reasons::new(reasons),
                }])),
            },
            ShapeExpr::Ref { idx } => self.prove_component(node, idx, hyp, schema, rdf),
            _ => unreachable!("check_node_connective called on a non-connective shape expression"),
        }
    }

    /// Proves `node@idx` as a component of a connective, with the same result
    /// [`Self::check_node_ref`] gives for a component found in the typing. A pair
    /// that is already being proved up the stack counts as [`assumed`], as in
    /// `prove` for its dependencies.
    fn prove_component<R>(
        &mut self,
        node: &Node,
        idx: &ShapeLabelIdx,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
        schema: &SchemaIR,
        rdf: &R,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        match self.prove_or_assume(node, idx, hyp, schema, rdf)? {
            Either::Right(_) => pass(Reason::ShapeRef {
                node: node.clone(),
                idx: *idx,
            }),
            Either::Left(errors) => fail(ValidatorError::ShapeRefFailed {
                node: Box::new(node.clone()),
                idx: *idx,
                errors: ValidatorErrors::new(without_nested_references(errors)),
            }),
        }
    }

    /// [`Self::prove`], or what is [`assumed`] for a pair that is already being proved.
    fn prove_or_assume<R>(
        &mut self,
        node: &Node,
        idx: &ShapeLabelIdx,
        hyp: &mut Vec<(Node, ShapeLabelIdx)>,
        schema: &SchemaIR,
        rdf: &R,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        let key = (node.clone(), *idx);
        if hyp.contains(&key) {
            self.hyp_deps.insert(key);
            return Ok(assumed(idx, schema));
        }
        prove_deeper(|| self.prove(node, idx, hyp, schema, rdf))
    }

    /// The components of a connective with their position, those that need no
    /// data from the graph first: node constraints and pairs already proved.
    fn cheapest_first(&self, node: &Node, exprs: &[ShapeLabelIdx], schema: &SchemaIR) -> Vec<(usize, ShapeLabelIdx)> {
        let mut ordered: Vec<_> = exprs.iter().copied().enumerate().collect();
        ordered.sort_by_key(|(_, e)| {
            let known = self.typing.get(&(node.clone(), *e)).is_some();
            let no_data = schema
                .find_shape_idx(e)
                .is_some_and(|info| matches!(info.expr(), ShapeExpr::NodeConstraint(_) | ShapeExpr::Empty));
            !(known || no_data)
        });
        ordered
    }

    pub(crate) fn check_node_shape_expr<R>(
        &self,
        idx: &ShapeLabelIdx,
        node: &Node,
        se: &ShapeExpr,
        schema: &SchemaIR,
        rdf: &R,
        typing: &RefTyping,
    ) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        match se {
            ShapeExpr::ShapeAnd { exprs, .. } => {
                /*tracing::debug!(
                    "Checking node {node} with AND, typing: [{}]",
                    typing.iter().map(|(n, l)| format!("{n}@{l}")).join(", ")
                );*/
                let mut reasons_collection = Vec::new();
                for e in exprs {
                    match self.check_node_ref(node, e, typing)? {
                        Either::Left(errors) => {
                            /*trace!(
                                "AND failed at component {e} for node {node}\nErrors: {}\nTyping: {}",
                                errors.iter().map(|err| format!("{err}")).join(", "),
                                typing.iter().map(|(n, l)| format!("{n}@{l}")).join(", ")
                            );*/
                            return Ok(Either::Left(vec![ValidatorError::ShapeAndError {
                                shape_expr: *e,
                                node: Box::new(node.clone()),
                                errors: ValidatorErrors::new(errors),
                            }]));
                        },
                        Either::Right(reasons) => {
                            reasons_collection.push(reasons);
                        },
                    }
                }
                Ok(Either::Right(vec![Reason::ShapeAnd {
                    node: node.clone(),
                    se: Box::new(se.clone()),
                    reasons: reasons_collection,
                }]))
            },
            ShapeExpr::ShapeOr { exprs, .. } => {
                let mut errors_collection = Vec::new();
                for e in exprs {
                    match self.check_node_ref(node, e, typing)? {
                        Either::Left(errors) => {
                            /*trace!(
                                "OR branch {e} failed for node {node}\nErrors: {}\nTyping: {}",
                                errors.iter().map(|err| format!("{err}")).join(", "),
                                typing.iter().map(|(n, l)| format!("{n}@{l}")).join(", ")
                            );*/
                            errors_collection.push((*e, ValidatorErrors::new(errors)));
                        },
                        Either::Right(reasons) => {
                            return Ok(Either::Right(vec![Reason::ShapeOr {
                                shape_expr: *e,
                                node: node.clone(),
                                reasons: Reasons::new(reasons),
                            }]));
                        },
                    }
                }
                // If we didn't return inside the loop, all branches failed
                Ok(Either::Left(vec![ValidatorError::ShapeOrError {
                    shape_expr: Box::new(se.clone()),
                    node: Box::new(node.clone()),
                    errors: errors_collection.clone(),
                }]))
            },
            ShapeExpr::ShapeNot { expr, .. } => {
                let result = self.check_node_ref(node, expr, typing)?;
                match result {
                    Either::Left(errors) => Ok(Either::Right(vec![Reason::ShapeNot {
                        node: node.clone(),
                        shape_expr: se.clone(),
                        errors_evidences: ValidatorErrors::new(errors),
                    }])),
                    Either::Right(reasons) => Ok(Either::Left(vec![ValidatorError::ShapeNotError {
                        node: Box::new(node.clone()),
                        shape_expr: Box::new(se.clone()),
                        reasons: Reasons::new(reasons),
                    }])),
                }
            },
            ShapeExpr::NodeConstraint(nc) => {
                // TODO: In the case of a node constraint...is the context only the subject?
                let ctx = SemanticActionContext::subject(node).with_registry(self.semantic_actions(schema));
                match nc.cond().matches(node, &ctx) {
                    Ok(_pending) => {
                        // We ignore pending nodes here, as node constraints are not expected to generate pending nodes
                        pass(Reason::NodeConstraint {
                            node: node.clone(),
                            nc: (**nc).clone(),
                        })
                    },
                    Err(err) => fail(ValidatorError::RbeError(err)),
                }
            },
            ShapeExpr::Shape(shape) => {
                if shape.extends().is_empty() {
                    self.check_node_shape(idx, node, shape, schema, rdf, None, typing)
                } else {
                    Extended::new(self, node, schema, rdf, typing).check(idx, shape, None)
                }
            },
            ShapeExpr::External {} => {
                let label = schema.shape_label_from_idx(idx);
                let ctx = ExternalResolveCtx {
                    node,
                    shape_idx: *idx,
                    shape_label: label,
                    schema,
                };
                match self.config.external_resolvers().dispatch(&ctx) {
                    DispatchOutcome::Conformant { resolver, rationale } => {
                        debug!("EXTERNAL conformant for {node}@{idx} via '{resolver}': {rationale}");
                        pass(Reason::External {
                            node: node.clone(),
                            resolver,
                            rationale,
                        })
                    },
                    DispatchOutcome::NonConformant { resolver, rationale } => {
                        debug!("EXTERNAL non-conformant for {node}@{idx} via '{resolver}': {rationale}");
                        fail(ValidatorError::ExternalShapeRejected {
                            node: Box::new(node.clone()),
                            idx: *idx,
                            resolver,
                            rationale,
                        })
                    },
                    DispatchOutcome::Abstain => {
                        debug!("EXTERNAL unresolved for {node}@{idx}: no resolver answered");
                        fail(ValidatorError::ExternalShapeUnresolved {
                            node: Box::new(node.clone()),
                            idx: *idx,
                        })
                    },
                }
            },
            ShapeExpr::Ref { idx } => self.check_node_ref(node, idx, typing),
            ShapeExpr::Empty => pass(Reason::Empty { node: node.clone() }),
        }
    }

    fn check_node_ref(&self, node: &Node, idx: &ShapeLabelIdx, typing: &RefTyping) -> Result<ValidationResult> {
        /*debug!("Checking node {node} with shape ref {idx}"); */

        // If the node is already in the typing, we can return true
        if typing.contains(&(node.clone(), *idx)) {
            pass(Reason::ShapeRef {
                node: node.clone(),
                idx: *idx,
            })
        } else {
            let errors = without_nested_references(typing.errors_for(&(node.clone(), *idx)));
            fail(ValidatorError::ShapeRefFailed {
                node: Box::new(node.clone()),
                idx: *idx,
                errors: ValidatorErrors::new(errors),
            })
        }
    }

    pub(crate) fn check_node_shape<R>(
        &self,
        idx: &ShapeLabelIdx,
        node: &Node,
        shape: &Shape,
        schema: &SchemaIR,
        rdf: &R,
        given: Option<&Given>,
        typing: &RefTyping,
    ) -> Result<ValidationResult>
    where
        R: QueryRDF + NeighsRDF,
    {
        // A closed shape has no arcs with a predicate that no triple constraint has, not even one that is EXTRA
        let candidate_preds = shape.preds();
        let (values, reminder) = self.arcs(node, candidate_preds.clone(), rdf, given)?;
        let actions = self.semantic_actions(schema);
        let values_ctx = values
            .iter()
            .map(|(p, v)| {
                (
                    p.clone(),
                    v.clone(),
                    SemanticActionContext::arc(node, p, v).with_registry(actions.clone()),
                )
            })
            .filter(|(pred, value, ctx)| {
                // Strict predicates (not in EXTRA) always go into M^∈.
                if !shape.extra().contains(pred) {
                    return true;
                }
                // Lenient predicates (in EXTRA): only values that satisfy a leaf condition
                // participate in the RBE; non-matching values fall into M^∉ and are ignored.
                matches_any_leaf(shape.triple_expr(), pred, value, ctx, typing)
            })
            .collect::<Vec<_>>();
        if shape.is_closed() && !reminder.is_empty() {
            return fail(ValidatorError::ClosedShapeWithRemainderPreds {
                idx: *idx,
                remainder: Preds::new(reminder),
                declared: Preds::new(candidate_preds),
            });
        }
        let stopped = Cell::new(false);
        let stop = self.until_stopped(&stopped);
        check_expr_neigh(
            shape.triple_expr(),
            &values_ctx,
            node,
            shape,
            idx,
            &actions,
            typing,
            &stop,
        )
    }

    fn cnv_iri<S>(&self, iri: S::IRI) -> Pred
    where
        S: NeighsRDF,
    {
        let iri_string = iri.as_str();
        let iri_s = iri!(iri_string);
        Pred::from(iri_s)
    }

    fn cnv_object<S>(&self, term: &S::Term) -> Result<Node>
    where
        S: NeighsRDF,
    {
        let obj = term
            .clone()
            .try_into()
            .map_err(|_| ValidatorError::TermToRDFNodeFailed {
                term: format!("{term}"),
            })?;
        Ok(Node::from(obj))
    }

    /// Get the neighbours of a node for a list of predicates
    /// Returns a tuple (values, remainder) where:
    /// - values is a list of pairs (pred, node) where pred.is_direct() determines direction:
    ///   if true, node is the outgoing object; if false, node is the incoming subject.
    ///   They come in the order of the predicates in the schema, so the semantic actions do too
    /// - remainder is the list of outgoing predicates on the node not present in preds as direct predicates
    pub(crate) fn neighs<S>(&self, node: &Node, preds: Vec<Pred>, rdf: &S) -> Result<Neighs>
    where
        S: NeighsRDF,
    {
        let node_term = self.get_rdf_node(node, rdf);

        let (outgoing_preds, incoming_preds): (Vec<_>, Vec<_>) = preds.iter().partition(|pred| pred.is_direct());
        let outgoing_iris: Vec<S::IRI> = outgoing_preds.iter().map(|p| p.iri().clone().into()).collect();
        let incoming_iris: Vec<S::IRI> = incoming_preds.iter().map(|p| p.iri().clone().into()).collect();

        let mut outgoing = HashMap::new();
        let mut reminder_preds = Vec::new();

        if let Ok(subject) = S::term_as_subject(&node_term) {
            let (arcs, reminder) = rdf
                .outgoing_arcs_from_list(&subject, &outgoing_iris)
                .map_err(|e| self.cnv_err::<S>(e))?;
            outgoing = arcs;
            for r in reminder {
                let iri_r = self.cnv_iri::<S>(r.clone());
                reminder_preds.push(iri_r);
            }
        }

        let mut incoming = HashMap::new();
        if !incoming_iris.is_empty() {
            incoming = rdf
                .incoming_arcs_from_list(&node_term, &incoming_iris)
                .map_err(|e| self.cnv_err::<S>(e))?;
        }

        let mut result = Vec::new();
        for pred in &preds {
            let iri: S::IRI = pred.iri().clone().into();
            if pred.is_direct() {
                for object in outgoing.remove(&iri).into_iter().flatten() {
                    result.push((pred.clone(), self.cnv_object::<S>(&object)?));
                }
            } else {
                for subject in incoming.remove(&iri).into_iter().flatten() {
                    let subject: S::Term = subject.into();
                    result.push((pred.clone(), self.cnv_object::<S>(&subject)?));
                }
            }
        }

        self.record_read(node, &result)?;
        Ok((result, reminder_preds))
    }

    /// Pushes the arcs `neighs` read into the read sink, if one is installed:
    /// an outgoing arc as `(node, pred, value)`, an incoming one as
    /// `(value, pred, node)`.
    /// Also logs them, distinct and in reading order, when an invalid sink is
    /// installed, to tell the invalid triples apart once the validation ends.
    fn record_read(&self, node: &Node, arcs: &[(Pred, Node)]) -> Result<()> {
        let read_sink = self.config.read_sink();
        let log = self.config.invalid_sink().is_some();
        if read_sink.is_none() && !log {
            return Ok(());
        }
        let triples = arcs_to_triples(node, arcs)?;
        if log {
            self.read_log
                .lock()
                .map_err(|e| sink_failed(e.to_string()))?
                .extend(triples.iter().cloned());
        }
        match read_sink {
            Some(sink) => push_triples(sink, triples),
            None => Ok(()),
        }
    }

    /// Pushes the valid subgraph into the valid sink and the invalid one into the
    /// invalid sink, for those installed. The valid subgraph has the arcs matched
    /// by the conformant pairs checked so far, and by the pairs they rely on,
    /// transitively: a pair that turned out not to conform contributes nothing.
    /// The invalid subgraph has the triples read that are not in the valid one.
    pub(crate) fn record_valid(&self) -> Result<()> {
        let valid_sink = self.config.valid_sink();
        let invalid_sink = self.config.invalid_sink();
        if valid_sink.is_none() && invalid_sink.is_none() {
            return Ok(());
        }
        let mut valid = IndexSet::new();
        for (node, arcs) in self.valid_arcs() {
            valid.extend(arcs_to_triples(&node, &arcs)?);
        }
        if let Some(sink) = invalid_sink {
            let read = self.read_log.lock().map_err(|e| sink_failed(e.to_string()))?;
            push_triples(sink, read.iter().filter(|t| !valid.contains(*t)).cloned())?;
        }
        if let Some(sink) = valid_sink {
            push_triples(sink, valid)?;
        }
        Ok(())
    }

    /// The arcs, grouped by focus node, that justify the conformant pairs checked
    /// so far (see [`Reason::collect_matched`]), following the pairs they rely on.
    pub fn valid_arcs(&self) -> Vec<(Node, Vec<(Pred, Node)>)> {
        let mut queue: Vec<PosAtom> = self
            .checked
            .iter()
            .filter_map(|atom| match atom {
                Atom::Pos(pa) => Some(pa.clone()),
                Atom::Neg(_) => None,
            })
            .collect();
        queue.reverse();
        let mut visited = HashSet::new();
        let mut arcs = Vec::new();
        while let Some(pa) = queue.pop() {
            if !visited.insert(pa.clone()) {
                continue;
            }
            let mut refs = Vec::new();
            match self.typing.get(&pa) {
                Some(Either::Right(reasons)) => reasons.iter().for_each(|r| r.collect_matched(&mut arcs, &mut refs)),
                Some(Either::Left(_)) => continue,
                None => self
                    .find_reasons(&pa)
                    .iter()
                    .for_each(|r| r.collect_matched(&mut arcs, &mut refs)),
            }
            refs.reverse();
            queue.extend(refs.into_iter().filter(|r| !visited.contains(r)));
        }
        arcs
    }
}

/// Pushes `arcs` of `node` into `sink`: an outgoing arc as `(node, pred, value)`,
/// an incoming one as `(value, pred, node)`.
fn sink_failed(error: String) -> ValidatorError {
    ValidatorError::ReadSinkFailed { error }
}

/// The triples of `arcs` of `node`: an outgoing arc as `(node, pred, value)`, an
/// incoming one as `(value, pred, node)`.
fn arcs_to_triples(node: &Node, arcs: &[(Pred, Node)]) -> Result<Vec<oxrdf::Triple>> {
    let mut triples = Vec::with_capacity(arcs.len());
    for (pred, value) in arcs {
        let (subject, object) = if pred.is_direct() { (node, value) } else { (value, node) };
        let subject: oxrdf::NamedOrBlankNode = subject
            .as_object()
            .clone()
            .try_into()
            .map_err(|e| sink_failed(format!("{e}")))?;
        let predicate: oxrdf::NamedNode = pred.iri().clone().into();
        let object: oxrdf::Term = object.as_object().clone().into();
        triples.push(oxrdf::Triple::new(subject, predicate, object));
    }
    Ok(triples)
}

fn push_triples(sink: &rudof_rdf_sink::TriplesSink, triples: impl IntoIterator<Item = oxrdf::Triple>) -> Result<()> {
    let mut sink = sink.0.lock().map_err(|e| sink_failed(e.to_string()))?;
    for triple in triples {
        sink.push(triple).map_err(|e| sink_failed(e.to_string()))?;
    }
    Ok(())
}

impl Engine {
    fn cnv_err<S>(&self, err: S::Err) -> ValidatorError
    where
        S: NeighsRDF,
    {
        tracing::trace!("cnv_err: {err}");
        ValidatorError::SRDFError { error: err.to_string() }
    }

    fn get_rdf_node<S>(&self, node: &Node, _rdf: &S) -> S::Term
    where
        S: NeighsRDF,
    {
        match node.as_object() {
            Object::Iri(iri_s) => {
                let iri: S::IRI = iri_s.clone().into();
                iri.into().into()
            },
            Object::BlankNode(id) => {
                let bnode: S::BNode = BlankNode::new(id);
                bnode.into()
            },
            Object::Literal(lit) => {
                let lit: S::Literal = lit.clone().into();
                let term: S::Term = lit.into();
                term
            },
            Object::Triple { .. } => node.as_object().clone().into(),
        }
    }

    /// What runs the semantic actions of `schema`.
    pub(crate) fn semantic_actions(&self, schema: &SchemaIR) -> Arc<SemanticActionsRegistry> {
        self.config.semantic_actions(schema)
    }

    /// Whether the start actions of `schema` allow a validation.
    fn check_start_acts(&self, schema: &SchemaIR) -> Result<bool> {
        let registry = self.semantic_actions(schema);
        let context = SemanticActionContext::new_start_act_context().with_registry(registry.clone());
        for act in schema.start_acts() {
            let parameter = act.code().map(String::as_str);
            let result = registry.run_action(act.name(), parameter, &context);
            if let Err(err) = result {
                tracing::error!("Start action {act} failed with error: {err}");
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn insert_pending(&mut self, atom: &Atom) {
        self.pending.insert((*atom).clone());
    }
}

/// What a pair with this shape counts as while it is being proved, without reasons: a yes, but a no for one that
/// [`SchemaIR::is_negated`].
fn assumed(idx: &ShapeLabelIdx, schema: &SchemaIR) -> ValidationResult {
    if schema.is_negated(idx) {
        Either::Left(Vec::new())
    } else {
        Either::Right(Vec::new())
    }
}

/// Whether `se` only combines other shapes (AND/OR/NOT/reference), so it can be
/// checked without the neighbourhood of the node.
fn is_connective(se: &ShapeExpr) -> bool {
    matches!(
        se,
        ShapeExpr::ShapeAnd { .. } | ShapeExpr::ShapeOr { .. } | ShapeExpr::ShapeNot { .. } | ShapeExpr::Ref { .. }
    )
}

/// Runs a nested proof with enough stack. A proof recurses once per reference it
/// follows, so its depth grows with the length of the reference chains in the
/// data (thousands of nodes in a long `ex:knows` cycle), which overflows a fixed
/// thread stack (1 MiB for the main thread on Windows). The stack grows on the
/// heap instead, in 8 MiB segments, whenever less than 256 KiB are left.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn prove_deeper<T>(proof: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(256 * 1024, 8 * 1024 * 1024, proof)
}

#[cfg(target_family = "wasm")]
pub(crate) fn prove_deeper<T>(proof: impl FnOnce() -> T) -> T {
    proof()
}

pub(crate) fn pass(reason: Reason) -> Result<ValidationResult> {
    Ok(Either::Right(vec![reason]))
}

pub(crate) fn fail(err: ValidatorError) -> Result<ValidationResult> {
    Ok(Either::Left(vec![err]))
}

/// The arcs a successful match of a triple expression against `neighs` used: all of
/// them, as the expression is matched against the whole bag.
fn matched_arcs(neighs: &[(Pred, Node, SemanticActionContext)]) -> Vec<(Pred, Node)> {
    neighs.iter().map(|(p, v, _)| (p.clone(), v.clone())).collect()
}

/// Runs the semantic actions of the groups, and of the shape itself, that a match of `expr` with
/// the components `matched` has a part for.
pub(crate) fn run_group_sem_acts(
    expr: &Expr,
    matched: &[Component],
    node: &Node,
    actions: &Arc<SemanticActionsRegistry>,
) -> std::result::Result<(), ValidatorError> {
    let context = SemanticActionContext::subject(node).with_registry(actions.clone());
    for condition in expr.group_conditions(matched) {
        condition.matches(node, &context).map_err(ValidatorError::RbeError)?;
    }
    Ok(())
}

/// With more ways than this to give the values of a node to triple constraints, they aren't tried one by one.
pub(crate) const MANY_WAYS: usize = 64;

pub(crate) fn check_expr_neigh(
    expr: &Expr,
    neighs: &[(Pred, Node, SemanticActionContext)],
    node: &Node,
    shape: &Shape,
    idx: &ShapeLabelIdx,
    actions: &Arc<SemanticActionsRegistry>,
    typing: &RefTyping,
    stop: &dyn Fn() -> bool,
) -> Result<ValidationResult> {
    /*trace!(
        "Checking expr {} with neighs: [{}]",
        expr,
        neighs.iter().map(|(p, o, _ctx)| format!("{p} {o}")).join(", ")
    );*/
    let passed = |pending_values: &Pending<Pred, Node, ShapeLabelIdx>| {
        pass(Reason::Shape {
            node: node.clone(),
            shape: Box::new(shape.clone()),
            idx: *idx,
            matched: Matched {
                arcs: matched_arcs(neighs),
                refs: pending_values.iter_vr().map(|(n, idx, _)| (n.clone(), *idx)).collect(),
            },
        })
    };
    let mut result_iter = expr.matches(neighs.to_vec())?;
    let many = result_iter.ways() > MANY_WAYS;
    if many {
        let found = expr.find_match(
            neighs,
            |value, idx| typing.contains(&(value.clone(), *idx)),
            |matched| run_group_sem_acts(expr, matched, node, actions).is_ok(),
            stop,
        );
        if let Some(pending_values) = found {
            return passed(&pending_values);
        }
        if stop() {
            return Err(Engine::stopped(node, idx));
        }
        // Nothing matches, and some of the ways and reasons are enough to say why
        result_iter.stop_after(MANY_WAYS);
    }
    let first_result = result_iter.next();
    if first_result.is_none() {
        /*debug!(
            "expr {expr} produced no candidates for neighs: [{}]",
            neighs.iter().map(|(p, o, _ctx)| format!("{p} {o}")).join(", ")
        );*/
        let mut reasons: Vec<NoMatchReason> = result_iter
            .failed_candidates()
            .iter()
            .map(
                |(candidate, predicate, value, component, error)| NoMatchReason::ConditionFailed {
                    candidate: candidate.clone(),
                    predicate: predicate.clone(),
                    value: value.clone(),
                    error: error.clone(),
                    constraint: constraint_ref(expr, component.as_ref()),
                },
            )
            .collect();
        for (candidate, err) in result_iter.failed_cardinality() {
            if many && reasons.len() >= MANY_WAYS {
                break;
            }
            match expr.cardinality_violations(err) {
                Ok(violations) => {
                    for (component, predicate, expected, current) in violations {
                        reasons.push(NoMatchReason::CardinalityFailed {
                            candidate: candidate.clone(),
                            predicate,
                            expected,
                            current,
                            constraint: constraint_ref(expr, Some(&component)),
                        });
                    }
                },
                Err(detail) => reasons.push(NoMatchReason::Other {
                    candidate: candidate.clone(),
                    detail,
                }),
            }
        }
        if many {
            reasons.truncate(MANY_WAYS);
        }
        return fail(ValidatorError::NoMatchesFound {
            node: Box::new(node.clone()),
            shape: Box::new(shape.clone()),
            idx: *idx,
            reasons,
        });
    }
    let mut errors = Vec::new();
    let mut next_result = first_result;
    while let Some(result) = next_result {
        /*trace!(
            "Result of {expr} with neighs: {}: {:?}",
            neighs.iter().map(|(p, o, _ctx)| format!("{p} {o}")).join(", "),
            result
        );*/
        match result {
            Ok(pending_values) => {
                let mut failed_pending = Vec::new();
                // Check if all pending values are in typing
                for (n, idx, ks) in pending_values.iter_vr() {
                    let pair = (n.clone(), *idx);
                    if !typing.contains(&pair) {
                        /*tracing::trace!(
                            "Pending value ({},{}) is not in typing, keys: [{}]",
                            n.clone(),
                            *idx,
                            ks.iter().map(|k| k.to_string()).join(", ")
                        );*/
                        failed_pending.push((
                            n.clone(),
                            *idx,
                            ks.iter().cloned().collect::<Vec<_>>(),
                            without_nested_references(typing.errors_for(&pair)),
                        ))
                        // TODO: if (stop_at_first) break
                        // We don't need to compute all the failed pending values once we find the first pair
                    }
                }
                if !failed_pending.is_empty() {
                    errors.push(ValidatorError::FailedPending { failed_pending })
                } else {
                    match run_group_sem_acts(expr, result_iter.matched_components(), node, actions) {
                        Ok(()) => return passed(&pending_values),
                        Err(error) => errors.push(error),
                    }
                }
            },
            Err(err) => {
                // debug!("Result with error: {err}");
                // The failing candidate's (predicate, value) pair is recorded in
                // `failed_candidates` as soon as its condition is checked (see
                // `IterCartesianProduct::next` in rbe_table.rs), even though we
                // bailed out here instead of exhausting the iterator. Recover it
                // so the reported error can name the node and property involved,
                // not just the bare condition failure.
                if let Some((candidate, predicate, value, component, error)) = result_iter.failed_candidates().last() {
                    return fail(ValidatorError::NoMatchesFound {
                        node: Box::new(node.clone()),
                        shape: Box::new(shape.clone()),
                        idx: *idx,
                        reasons: vec![NoMatchReason::ConditionFailed {
                            candidate: candidate.clone(),
                            predicate: predicate.clone(),
                            value: value.clone(),
                            error: error.clone(),
                            constraint: constraint_ref(expr, component.as_ref()),
                        }],
                    });
                }
                // No neighbour could be given to any triple constraint: report the triple
                // constraints that needed one, as cardinality failures, instead of the bare
                // "no candidates" of the matcher.
                if matches!(
                    err,
                    RbeError::EmptyCandidatesNoValues { .. } | RbeError::EmptyCandidates { .. }
                ) && let Ok(violations) = expr.violations_without_values()
                    && !violations.is_empty()
                {
                    let reasons = violations
                        .into_iter()
                        .map(
                            |(component, predicate, expected, current)| NoMatchReason::CardinalityFailed {
                                candidate: Vec::new(),
                                predicate,
                                expected,
                                current,
                                constraint: constraint_ref(expr, Some(&component)),
                            },
                        )
                        .collect();
                    return fail(ValidatorError::NoMatchesFound {
                        node: Box::new(node.clone()),
                        shape: Box::new(shape.clone()),
                        idx: *idx,
                        reasons,
                    });
                }
                return fail(ValidatorError::RbeError(err));
            },
        }
        next_result = result_iter.next();
    }
    // If we reach this point, all results have been processed and all of them have pending values that are not in typing
    // or a semantic action that failed, so the shape failed
    // We can collect all the failed pending values from all the results and return them as errors
    /*debug!(
        "expr failed {expr} with neighs: [{}]. No matching found. Errors: [{}]",
        neighs.iter().map(|(p, o, _ctx)| format!("{p} {o}")).join(", "),
        errors.iter().map(|e| format!("{e}")).join(", ")
    );*/
    fail(ValidatorError::ShapeFailed {
        node: Box::new(node.clone()),
        shape: Box::new(shape.clone()),
        idx: *idx,
        errors,
    })
}

/// The triple constraint `component` of `expr` is, named by the shape `expr` belongs to.
pub(crate) fn constraint_ref(expr: &Expr, component: Option<&Component>) -> Option<ConstraintRef> {
    Some((*expr.owner()?, *component?))
}

/*
fn show_partition(partition: &PartitionInfo) -> String {
    let (maybe_label, _rbes, neighs_subset) = partition;
    let label_str = maybe_label.map(|l| l.to_string()).unwrap_or("[]".to_string());
    let neighs_str = neighs_subset.iter().map(|(p, o, _ctx)| format!("{p} {o}")).join(", ");
    format!("{} -> [{}]", label_str, neighs_str)
}

fn show_result(
    result: &Either<Vec<ValidatorError>, Vec<Reason>>,
    nodes_prefixmap: &PrefixMap,
    schema: &SchemaIR,
    width: usize,
) -> Result<String> {
    match result {
        Either::Left(errors) => {
            let es: Vec<Result<String>> = errors
                .iter()
                .map(|e| {
                    e.show_qualified(nodes_prefixmap, schema, width)
                        .map_err(ValidatorError::PrefixMapError)
                })
                .collect();
            let vs: Vec<String> = es.into_iter().collect::<Result<Vec<_>>>()?;
            Ok(vs.join(", "))
        },
        Either::Right(reasons) => {
            let rs: Vec<Result<String>> = reasons
                .iter()
                .map(|r| {
                    r.show_qualified(nodes_prefixmap, schema, width)
                        .map_err(ValidatorError::PrefixMapError)
                })
                .collect();
            let vs: Vec<String> = rs.into_iter().collect::<Result<Vec<_>>>()?;
            Ok(vs.join(", "))
        },
    }
}*/

/// Returns true if `(pred, value)` satisfies at least one leaf condition in `expr`.
///
/// For `MatchCond::Ref` leaves (shape references, but also compound value
/// expressions such as `NOT [...]`, which compile to references) the value is
/// excluded only when `typing` says the referenced shape definitely failed for
/// it; otherwise it is kept in M^∈ conservatively and the RBE / pending-typing
/// path decides.
pub(crate) fn matches_any_leaf(
    expr: &Expr,
    pred: &Pred,
    value: &Node,
    ctx: &SemanticActionContext,
    typing: &RefTyping,
) -> bool {
    for (_, key, cond) in expr.components() {
        if key != pred {
            continue;
        }
        if let Ok(pending) = cond.matches(value, ctx) {
            let refuted = pending
                .iter_vr()
                .any(|(n, idx, _)| typing.is_failed(&(n.clone(), *idx)));
            if !refuted {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ValidatorConfig;
    use rudof_iri::IriS;
    use rudof_rdf::rdf_core::RDFFormat;
    use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};

    // :alice :knows :bob .
    // :carol :knows :alice .
    // :alice :age  30 .       (outgoing pred not requested in some tests)
    const TEST_GRAPH: &str = r#"
        prefix : <http://example.org/>
        :alice :knows :bob .
        :carol :knows :alice .
        :alice :age 30 .
    "#;

    fn make_graph() -> OxigraphInMemory {
        OxigraphInMemory::from_str(TEST_GRAPH, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap()
    }

    fn engine() -> Engine {
        Engine::new(&ValidatorConfig::default())
    }

    fn alice() -> Node {
        Node::iri(IriS::new_unchecked("http://example.org/alice"))
    }

    fn bob() -> Node {
        Node::iri(IriS::new_unchecked("http://example.org/bob"))
    }

    fn carol() -> Node {
        Node::iri(IriS::new_unchecked("http://example.org/carol"))
    }

    fn pred_knows_direct() -> Pred {
        Pred::new(IriS::new_unchecked("http://example.org/knows"), true)
    }

    fn pred_knows_inverse() -> Pred {
        Pred::new(IriS::new_unchecked("http://example.org/knows"), false)
    }

    fn pred_age_direct() -> Pred {
        Pred::new(IriS::new_unchecked("http://example.org/age"), true)
    }

    // Requesting only a direct predicate returns matching outgoing arcs;
    // the remainder contains all other outgoing predicates on the node.
    #[test]
    fn test_neighs_direct_pred() {
        let (values, remainder) = engine()
            .neighs(&alice(), vec![pred_knows_direct()], &make_graph())
            .unwrap();

        assert_eq!(values.len(), 1);
        assert!(values.contains(&(pred_knows_direct(), bob())));
        // :age is an outgoing pred of alice that was not requested
        assert_eq!(remainder.len(), 1);
        assert!(remainder.contains(&pred_age_direct()));
    }

    // Requesting only an inverse predicate returns matching incoming arcs
    // with is_direct = false; all outgoing preds go to the remainder.
    #[test]
    fn test_neighs_inverse_pred() {
        let (values, remainder) = engine()
            .neighs(&alice(), vec![pred_knows_inverse()], &make_graph())
            .unwrap();

        assert_eq!(values.len(), 1);
        assert!(values.contains(&(pred_knows_inverse(), carol())));
        // Both :knows and :age are outgoing preds of alice and none were requested directly
        assert!(remainder.contains(&pred_knows_direct()));
        assert!(remainder.contains(&pred_age_direct()));
    }

    // Requesting both a direct and an inverse predicate returns both kinds of arcs;
    // only outgoing preds not explicitly requested as direct end up in remainder.
    #[test]
    fn test_neighs_mixed_direct_and_inverse() {
        let preds = vec![pred_knows_direct(), pred_knows_inverse()];
        let (values, remainder) = engine().neighs(&alice(), preds, &make_graph()).unwrap();

        // outgoing :knows → bob  +  incoming :knows ← carol
        assert_eq!(values.len(), 2);
        assert!(values.contains(&(pred_knows_direct(), bob())));
        assert!(values.contains(&(pred_knows_inverse(), carol())));
        // :age was not requested as a direct pred, so it goes to remainder
        assert_eq!(remainder.len(), 1);
        assert!(remainder.contains(&pred_age_direct()));
    }

    // When preds is empty the values list is empty and every outgoing pred is in the remainder.
    #[test]
    fn test_neighs_empty_preds() {
        let (values, remainder) = engine().neighs(&alice(), vec![], &make_graph()).unwrap();

        assert!(values.is_empty());
        assert!(remainder.contains(&pred_knows_direct()));
        assert!(remainder.contains(&pred_age_direct()));
    }
}
