//! Checks a node against a shape that extends others.
//!
//! The arcs of the node are divided among the triple expression of the shape itself and those of all shapes that it
//! extends, directly or not. Each of them is there once, and has to match what it gets. What an extended shape says
//! after its `AND` has to hold over the arcs that went to it and to the shapes that it extends itself.
//!
//! See "matchesShape" in <https://shexspec.github.io/spec/>, and dev-docs/shex/feasibility-model.md.

use crate::engine::{
    Engine, MANY_WAYS, Neighs, check_expr_neigh, constraint_ref, fail, matches_any_leaf, pass, prove_deeper,
    run_group_sem_acts, without_nested_references,
};
use crate::no_match_reason::NoMatchReason;
use crate::ref_typing::RefTyping;
use crate::typing::ValidationResult;
use crate::{
    Matched, PartitionDisplay, PartitionsDisplay, Reason, Reasons, ValidatorError, ValidatorErrors,
    class_partitions_iter,
};
use either::Either;
use indexmap::{IndexMap, IndexSet};
use itertools::Itertools;
use rbe::{Component, Division, Limit, Place};
use rudof_rdf::rdf_core::{NeighsRDF, query::QueryRDF};
use shex_ast::ir::extend_alternative::{ExtendAlternative, ScopedConstraint};
use shex_ast::ir::preds::Preds;
use shex_ast::ir::schema_ir::SchemaIR;
use shex_ast::ir::semantic_action_context::SemanticActionContext;
use shex_ast::ir::semantic_actions_registry::SemanticActionsRegistry;
use shex_ast::ir::shape::Shape;
use shex_ast::ir::shape_expr::ShapeExpr;
use shex_ast::ir::shape_expr_info::ShapeExprInfo;
use shex_ast::{Expr, Node, Pred, ShapeLabelIdx};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

type Result<T> = std::result::Result<T, ValidatorError>;
type Value = (Pred, Node, SemanticActionContext);

/// The shape itself, or one that it extends.
type Part<'a> = (Option<ShapeLabelIdx>, &'a Shape);

/// What a shape expression sees of the arcs that were divided. All other arcs are in the data.
pub(crate) struct Given {
    arcs: Vec<(Pred, Node)>,
    /// Divided further out, but with predicates that the last division isn't about: these are there for who asks for
    /// them, and don't count for `CLOSED`.
    others: Vec<(Pred, Node)>,
    /// The predicates of all arcs that were divided.
    divided: Rc<HashSet<Pred>>,
}

impl Given {
    fn is_same(&self, other: &Given) -> bool {
        let same = |some: &[(Pred, Node)], others: &[(Pred, Node)]| {
            some == others || some.iter().collect::<HashSet<_>>() == others.iter().collect()
        };
        self.divided == other.divided && same(&self.arcs, &other.arcs) && same(&self.others, &other.others)
    }
}

impl Engine {
    /// The arcs of a node with these predicates, and the other predicates that it has: see [`Self::neighs`].
    pub(crate) fn arcs<R>(&self, node: &Node, preds: Vec<Pred>, rdf: &R, given: Option<&Given>) -> Result<Neighs>
    where
        R: NeighsRDF,
    {
        let Some(given) = given else {
            return self.neighs(node, preds, rdf);
        };
        let (divided, others): (Vec<_>, Vec<_>) = preds.into_iter().partition(|it| given.divided.contains(it));
        let divided: HashSet<_> = divided.into_iter().collect();
        let (asked, rest): (Vec<_>, Vec<_>) = given.arcs.iter().partition(|(pred, _)| divided.contains(pred));
        let also = given.others.iter().filter(|(pred, _)| divided.contains(pred));
        let mut arcs: Vec<_> = asked.into_iter().chain(also).cloned().collect();
        if !others.is_empty() {
            arcs.extend(self.neighs(node, others, rdf)?.0);
        }
        let rest = rest.into_iter().map(|(pred, _)| pred).filter(|it| it.is_direct());
        Ok((arcs, rest.unique().cloned().collect()))
    }
}

/// The check of a node.
pub(crate) struct Extended<'a, R> {
    engine: &'a Engine,
    node: &'a Node,
    schema: &'a SchemaIR,
    rdf: &'a R,
    typing: &'a RefTyping,
    actions: Arc<SemanticActionsRegistry>,
    /// An expression that is asked about the same arcs again before the answer counts as true, as in
    /// [`Engine::prove`].
    under_way: RefCell<HashMap<ShapeLabelIdx, Vec<Option<Rc<Given>>>>>,
}

impl<'a, R> Extended<'a, R>
where
    R: NeighsRDF + QueryRDF,
{
    pub(crate) fn new(
        engine: &'a Engine,
        node: &'a Node,
        schema: &'a SchemaIR,
        rdf: &'a R,
        typing: &'a RefTyping,
    ) -> Self {
        Extended {
            engine,
            node,
            schema,
            rdf,
            typing,
            actions: engine.semantic_actions(schema),
            under_way: RefCell::default(),
        }
    }

    /// Takes one alternative for each shape that `shape` extends, until all of them hold together.
    pub(crate) fn check(
        &self,
        idx: &ShapeLabelIdx,
        shape: &Shape,
        given: Option<&Rc<Given>>,
    ) -> Result<ValidationResult> {
        let alternatives: Vec<_> = shape
            .extends()
            .iter()
            .map(|it| self.schema.extend_alternatives(it))
            .collect();
        let mut chosen = vec![0; alternatives.len()];
        let mut errors = Vec::new();
        // An `OR` can have no members in ShExJ, and then there is nothing to choose
        let mut has_more = alternatives.iter().all(|these| !these.is_empty());
        while has_more {
            if self.engine.is_stopped() {
                return Err(Engine::stopped(self.node, idx));
            }
            let selection = alternatives
                .iter()
                .zip(&chosen)
                .fold(ExtendAlternative::default(), |all, (these, at)| all.merge(&these[*at]));
            match self.check_selection(idx, shape, &selection, given)? {
                Either::Right(reasons) => {
                    return pass(Reason::ShapeExtends {
                        node: self.node.clone(),
                        shape: Box::new(shape.clone()),
                        reasons: Reasons::new(reasons),
                    });
                },
                Either::Left(more) => {
                    let room = MANY_WAYS.saturating_sub(errors.len());
                    errors.extend(more.into_iter().take(room));
                },
            }
            let next = (0..chosen.len()).find(|it| chosen[*it] + 1 < alternatives[*it].len());
            has_more = next.is_some();
            if let Some(next) = next {
                chosen[next] += 1;
                chosen[..next].fill(0);
            }
        }
        fail(ValidatorError::ShapeFailed {
            node: Box::new(self.node.clone()),
            shape: Box::new(shape.clone()),
            idx: *idx,
            errors,
        })
    }

    fn check_selection(
        &self,
        idx: &ShapeLabelIdx,
        shape: &Shape,
        selection: &ExtendAlternative,
        given: Option<&Rc<Given>>,
    ) -> Result<ValidationResult> {
        let mut parts: Vec<Part<'_>> = vec![(None, shape)];
        for label in selection.bucket_shapes() {
            if let Some(ShapeExpr::Shape(extended)) = self.expression(label) {
                parts.push((Some(*label), extended));
            }
        }
        let preds: IndexSet<Pred> = parts.iter().flat_map(|(_, it)| it.preds()).collect();
        let preds: Vec<Pred> = preds.into_iter().collect();
        let (arcs, rest) = self
            .engine
            .arcs(self.node, preds.clone(), self.rdf, given.map(Rc::as_ref))?;
        if shape.is_closed() && !rest.is_empty() {
            return fail(ValidatorError::ClosedShapeWithRemainderPreds {
                idx: *idx,
                remainder: Preds::new(rest),
                declared: Preds::new(preds),
            });
        }

        let wanted = |(pred, value, ctx): &Value| {
            let mut expressions = parts.iter().map(|(_, it)| it.triple_expr());
            expressions.any(|it| matches_any_leaf(it, pred, value, ctx, self.typing))
        };
        let (values, others): (Vec<Value>, Vec<Value>) = arcs
            .into_iter()
            .map(|(pred, value)| {
                let ctx = SemanticActionContext::arc(self.node, &pred, &value).with_registry(self.actions.clone());
                (pred, value, ctx)
            })
            .partition(wanted);
        let wrong: Vec<_> = others
            .into_iter()
            .filter(|(pred, _, _)| !shape.extra().contains(pred))
            .collect();
        if !wrong.is_empty() {
            return Ok(Either::Left(self.why_unwanted(idx, shape, &parts, &wrong)));
        }

        // Without arcs of their own, constraints are about all that the shape sees
        let (divided, whole): (Vec<_>, Vec<_>) = selection
            .constraints()
            .iter()
            .partition(|it| !it.scope().is_empty() && self.shapes_in(it.expr()).next().is_some());
        let rest = Rest::new(self, given);
        let mut reasons = Vec::new();
        for constraint in whole {
            match rest.check(constraint.expr())? {
                Either::Right(more) => reasons.extend(more),
                Either::Left(errors) => return fail(self.constraint_failed(idx, shape, constraint, errors)),
            }
        }

        let selection = Selection::new(idx, shape, parts, values, &preds, divided, given.map(Rc::as_ref));
        match selection.divide(self)? {
            Either::Right(more) => {
                reasons.extend(more);
                Ok(Either::Right(reasons))
            },
            errors => Ok(errors),
        }
    }

    fn expression(&self, idx: &ShapeLabelIdx) -> Option<&'a ShapeExpr> {
        self.schema.find_shape_idx(idx).map(ShapeExprInfo::expr)
    }

    /// The shape expressions that `next` leads to.
    fn reached(
        &self,
        idx: &ShapeLabelIdx,
        next: impl Fn(&ShapeExpr) -> Vec<ShapeLabelIdx>,
    ) -> impl Iterator<Item = (ShapeLabelIdx, &'a Shape)> {
        let mut reached = IndexSet::from([*idx]);
        let mut at = 0;
        while let Some(idx) = reached.get_index(at) {
            let more = self.expression(idx).map(&next).unwrap_or_default();
            reached.extend(more);
            at += 1;
        }
        reached.into_iter().filter_map(|it| match self.expression(&it)? {
            ShapeExpr::Shape(shape) => Some((it, &**shape)),
            _ => None,
        })
    }

    /// All shapes that say whether the expression at `idx` holds, but those that a value refers to.
    fn shapes_in(&self, idx: &ShapeLabelIdx) -> impl Iterator<Item = (ShapeLabelIdx, &'a Shape)> {
        self.reached(idx, |it| match it {
            ShapeExpr::Shape(shape) => shape.extends().clone(),
            _ => it.direct_references(),
        })
    }

    /// The shapes that have to hold for the expression at `idx` to hold.
    fn needed_by(&self, idx: &ShapeLabelIdx) -> impl Iterator<Item = (ShapeLabelIdx, &'a Shape)> {
        self.reached(idx, |it| match it {
            ShapeExpr::ShapeAnd { .. } | ShapeExpr::Ref { .. } => it.direct_references(),
            _ => Vec::new(),
        })
    }

    fn constraint_failed(
        &self,
        idx: &ShapeLabelIdx,
        shape: &Shape,
        constraint: &ScopedConstraint,
        errors: Vec<ValidatorError>,
    ) -> ValidatorError {
        ValidatorError::ShapeExtendsError {
            node: Box::new(self.node.clone()),
            shape: Box::new(shape.clone()),
            idx: *idx,
            extends: *constraint.expr(),
            errors: ValidatorErrors::new(errors),
        }
    }

    /// Why none of the parts takes these values.
    fn why_unwanted(
        &self,
        idx: &ShapeLabelIdx,
        shape: &Shape,
        parts: &[Part<'_>],
        values: &[Value],
    ) -> Vec<ValidatorError> {
        let mut reasons = Vec::new();
        let mut failed_pending = Vec::new();
        for (pred, value, ctx) in values.iter().take(MANY_WAYS) {
            for expr in parts.iter().map(|(_, it)| it.triple_expr()) {
                for (component, _, cond) in expr.components().filter(|(_, key, _)| *key == pred) {
                    match cond.matches(value, ctx) {
                        Err(error) => reasons.push(NoMatchReason::ConditionFailed {
                            candidate: vec![(pred.clone(), value.clone())],
                            predicate: pred.clone(),
                            value: value.clone(),
                            error,
                            constraint: constraint_ref(expr, Some(&component)),
                        }),
                        Ok(pending) => {
                            let references = pending.iter_vr().map(|(value, idx, _)| (value.clone(), *idx));
                            for pair in references.filter(|it| !self.typing.contains(it)) {
                                let errors = without_nested_references(self.typing.errors_for(&pair));
                                failed_pending.push((pair.0, pair.1, vec![pred.clone()], errors));
                            }
                        },
                    }
                }
            }
        }
        reasons.truncate(MANY_WAYS);
        failed_pending.truncate(MANY_WAYS);
        let mut errors = Vec::new();
        if !reasons.is_empty() {
            errors.push(ValidatorError::NoMatchesFound {
                node: Box::new(self.node.clone()),
                shape: Box::new(shape.clone()),
                idx: *idx,
                reasons,
            });
        }
        if !failed_pending.is_empty() {
            errors.push(ValidatorError::FailedPending { failed_pending });
        }
        errors
    }
}

/// The parts of a shape, with one alternative for each shape that it extends, and the values to divide among them.
struct Selection<'a> {
    idx: &'a ShapeLabelIdx,
    shape: &'a Shape,
    parts: Vec<Part<'a>>,
    values: Vec<Value>,
    /// What is after the `AND` of extended shapes, each with its parts.
    constraints: Vec<(&'a ScopedConstraint, HashSet<usize>)>,
    /// All predicates of which arcs are divided, here or around it.
    divided: Rc<HashSet<Pred>>,
    /// Arcs that were divided around it, and aren't here.
    others: Vec<(Pred, Node)>,
}

impl<'a> Selection<'a> {
    fn new(
        idx: &'a ShapeLabelIdx,
        shape: &'a Shape,
        parts: Vec<Part<'a>>,
        values: Vec<Value>,
        preds: &[Pred],
        constraints: Vec<&'a ScopedConstraint>,
        given: Option<&Given>,
    ) -> Self {
        let preds: HashSet<_> = preds.iter().cloned().collect();
        let others = given.iter().flat_map(|it| it.arcs.iter().chain(&it.others));
        let others = others.filter(|(pred, _)| !preds.contains(pred)).cloned().collect();
        let around = given.iter().flat_map(|it| it.divided.iter().cloned());
        let places: HashMap<_, _> = parts.iter().enumerate().map(|(at, (label, _))| (*label, at)).collect();
        let with_parts = |it: &'a ScopedConstraint| {
            let scope = it.scope().iter().filter_map(|label| places.get(&Some(*label)));
            (it, scope.copied().collect())
        };
        Selection {
            idx,
            shape,
            constraints: constraints.into_iter().map(with_parts).collect(),
            values,
            divided: Rc::new(around.chain(preds).collect()),
            others,
            parts,
        }
    }

    /// Looks for a division with which all parts match and all constraints hold.
    fn divide<R>(&self, check: &Extended<'_, R>) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        let mentioned: HashSet<Pred> = self.parts.iter().flat_map(|(_, it)| it.preds()).collect();
        let mut limits: Vec<Limit<'_, _, _, _, _, _>> = Vec::new();
        let mut others = IndexMap::new();
        for (constraint, scope) in &self.constraints {
            let mut limited = HashSet::new();
            for (idx, shape) in check.needed_by(constraint.expr()) {
                if shape.extends().is_empty() && shape.preds().iter().all(|it| mentioned.contains(it)) {
                    limited.insert(idx);
                    limits.push(limit(shape, scope.clone()));
                }
            }
            others.extend(
                check
                    .shapes_in(constraint.expr())
                    .filter(|(idx, _)| !limited.contains(idx)),
            );
        }
        let division = Division {
            tables: self.parts.iter().map(|(_, it)| it.triple_expr()).collect(),
            limits,
            others: others.into_values().map(Shape::triple_expr).collect(),
        };

        let mut found = None;
        let mut errors = Vec::new();
        let holds = |value: &Node, idx: &ShapeLabelIdx| check.typing.contains(&(value.clone(), *idx));
        let accept = |places: &[Place]| match self.holds(check, places) {
            Ok(Either::Left(more)) => {
                if errors.len() < MANY_WAYS {
                    errors.push(ValidatorError::PartitionFailed {
                        node: Box::new(check.node.clone()),
                        shape: Box::new(self.shape.clone()),
                        idx: *self.idx,
                        partition: self.shown(places),
                        errors: ValidatorErrors::new(more),
                    });
                }
                false
            },
            result => {
                found = Some(result);
                true
            },
        };
        let stopped = Cell::new(false);
        let stop = check.engine.until_stopped(&stopped);
        division.find(&self.values, holds, accept, &stop);
        if let Some(found) = found {
            return found;
        }
        if stopped.get() {
            return Err(Engine::stopped(check.node, self.idx));
        }
        if errors.is_empty() {
            errors = self.why_undivided(check)?;
        }
        Ok(Either::Left(errors))
    }

    /// Whether the constraints hold with this division, and the actions of the parts allow it.
    fn holds<R>(&self, check: &Extended<'_, R>, places: &[Place]) -> Result<ValidationResult>
    where
        R: NeighsRDF + QueryRDF,
    {
        let mut matched: Vec<Vec<Component>> = vec![Vec::new(); self.parts.len()];
        for (part, component) in places {
            matched[*part].push(*component);
        }
        for ((_, shape), matched) in self.parts.iter().zip(&matched) {
            if let Err(error) = run_group_sem_acts(shape.triple_expr(), matched, check.node, &check.actions) {
                return fail(error);
            }
        }
        let mut reasons = Vec::new();
        for (constraint, scope) in &self.constraints {
            let theirs = self
                .values
                .iter()
                .zip(places)
                .filter(|(_, (part, _))| scope.contains(part));
            let given = Rc::new(Given {
                arcs: theirs
                    .map(|((pred, value, _), _)| (pred.clone(), value.clone()))
                    .collect(),
                others: self.others.clone(),
                divided: Rc::clone(&self.divided),
            });
            match Rest::new(check, Some(&given)).check(constraint.expr())? {
                Either::Right(more) => reasons.extend(more),
                Either::Left(errors) => {
                    return fail(check.constraint_failed(self.idx, self.shape, constraint, errors));
                },
            }
        }
        reasons.extend(self.reasons(check, places));
        Ok(Either::Right(reasons))
    }

    /// What each part has matched.
    fn reasons<R>(&self, check: &Extended<'_, R>, places: &[Place]) -> Vec<Reason> {
        let shown = self.shown(places);
        let part = |(at, (label, shape)): (usize, &Part<'_>)| {
            let values = self.values.iter().zip(places).filter(|(_, (part, _))| *part == at);
            let values: Vec<_> = values.map(|(value, (_, component))| (value, *component)).collect();
            let arcs: Vec<_> = values
                .iter()
                .map(|((pred, value, _), _)| (pred.clone(), value.clone()))
                .collect();
            let pending = shape.triple_expr().pending(values).unwrap_or_else(rbe::Pending::empty);
            let refs = pending.iter_vr().map(|(value, idx, _)| (value.clone(), *idx)).collect();
            Reason::PartitionComponent {
                node: check.node.clone(),
                shape: Box::new(self.shape.clone()),
                idx: *self.idx,
                maybe_label: *label,
                partition_idx: 0,
                partition: shown.clone(),
                neighs: arcs.iter().map(|(pred, value)| format!("{pred} {value}")).join(", "),
                reasons: Reasons::new(vec![Reason::Shape {
                    node: check.node.clone(),
                    shape: Box::new(self.shape.clone()),
                    idx: *self.idx,
                    matched: Matched { arcs, refs },
                }]),
            }
        };
        self.parts.iter().enumerate().map(part).collect()
    }

    fn shown(&self, places: &[Place]) -> PartitionsDisplay {
        let part = |(at, (label, shape)): (usize, &Part<'_>)| {
            let values = self.values.iter().zip(places).filter(|(_, (part, _))| *part == at);
            let values: Vec<_> = values.map(|(value, _)| value.clone()).collect();
            PartitionDisplay::new(*label, std::slice::from_ref(shape.triple_expr()), &values)
        };
        PartitionsDisplay::new(&self.parts.iter().enumerate().map(part).collect_vec())
    }

    /// Why the numbers of values don't fit.
    fn why_undivided<R>(&self, check: &Extended<'_, R>) -> Result<Vec<ValidatorError>> {
        let refuted = ValidatorError::TripleExprRefuted {
            node: Box::new(check.node.clone()),
            idx: *self.idx,
        };
        if self.values.len().max(1) * self.parts.len() > MANY_WAYS * MANY_WAYS {
            return Ok(vec![refuted]);
        }
        let mut errors = self.too_few(check)?;
        if errors.is_empty() {
            errors = self.wrong_divisions(check)?;
        }
        if errors.is_empty() {
            errors.push(refuted);
        }
        Ok(errors)
    }

    /// The parts that need more values than there are.
    fn too_few<R>(&self, check: &Extended<'_, R>) -> Result<Vec<ValidatorError>> {
        let mut errors = Vec::new();
        for (label, shape) in &self.parts {
            let expr = shape.triple_expr();
            let takes = |(pred, value, ctx): &&Value| matches_any_leaf(expr, pred, value, ctx, check.typing);
            let values: Vec<_> = self.values.iter().filter(takes).cloned().collect();
            let idx = label.unwrap_or(*self.idx);
            let stop = || check.engine.is_stopped();
            let result = check_expr_neigh(
                expr,
                &values,
                check.node,
                shape,
                &idx,
                &check.actions,
                check.typing,
                &stop,
            )?;
            for error in result.left().unwrap_or_default() {
                let ValidatorError::NoMatchesFound {
                    node,
                    shape,
                    idx,
                    mut reasons,
                } = error
                else {
                    continue;
                };
                reasons.retain(|it| match it {
                    NoMatchReason::CardinalityFailed { expected, current, .. } => *current < expected.min.value,
                    _ => false,
                });
                if !reasons.is_empty() {
                    errors.push(ValidatorError::NoMatchesFound {
                        node,
                        shape,
                        idx,
                        reasons,
                    });
                }
            }
        }
        Ok(errors)
    }

    /// Some of the divisions, each with the part that doesn't match.
    fn wrong_divisions<R>(&self, check: &Extended<'_, R>) -> Result<Vec<ValidatorError>> {
        let expr = |(label, shape): &Part<'_>| (*label, vec![shape.triple_expr().clone()]);
        let exprs: HashMap<_, Vec<Expr>> = self.parts.iter().map(expr).collect();
        let steps = Cell::new(0);
        let stop = || {
            steps.set(steps.get() + 1);
            steps.get() > MANY_WAYS * MANY_WAYS || check.engine.is_stopped()
        };
        let mut errors = Vec::new();
        let divisions = class_partitions_iter(&self.values, &exprs).until(&stop).take(MANY_WAYS);
        for (at, division) in divisions.enumerate() {
            let shown = division
                .iter()
                .map(|(label, exprs, values)| PartitionDisplay::new(*label, exprs, values));
            let shown = PartitionsDisplay::new(&shown.collect_vec());
            let shape = || Box::new(self.shape.clone());
            let node = || Box::new(check.node.clone());
            for (label, exprs, values) in &division {
                let mut wrong = Vec::new();
                for expr in exprs {
                    let result = check_expr_neigh(
                        expr,
                        values,
                        check.node,
                        self.shape,
                        self.idx,
                        &check.actions,
                        check.typing,
                        &stop,
                    )?;
                    wrong.extend(result.left().unwrap_or_default());
                }
                if wrong.is_empty() {
                    continue;
                }
                let component = ValidatorError::PartitionComponentFailed {
                    maybe_label: *label,
                    node: node(),
                    shape: shape(),
                    idx: *self.idx,
                    partition_idx: at,
                    partition: shown.clone(),
                    neighs: values
                        .iter()
                        .map(|(pred, value, _)| format!("{pred} {value}"))
                        .join(", "),
                    errors: ValidatorErrors::new(wrong),
                };
                errors.push(ValidatorError::PartitionFailed {
                    node: node(),
                    shape: shape(),
                    idx: *self.idx,
                    partition: shown.clone(),
                    errors: ValidatorErrors::new(vec![component]),
                });
                break;
            }
        }
        Ok(errors)
    }
}

/// A shape that has to match all that some parts get.
fn limit(
    shape: &Shape,
    scope: HashSet<usize>,
) -> Limit<'_, Pred, Node, ShapeLabelIdx, SemanticActionContext, shex_ast::cond_kind::CondKind> {
    let mentioned: HashSet<_> = shape.preds().into_iter().collect();
    Limit {
        table: shape.triple_expr(),
        scope,
        ignores: Box::new(move |pred| {
            if mentioned.contains(pred) {
                shape.extra().contains(pred)
            } else {
                !(shape.is_closed() && pred.is_direct())
            }
        }),
    }
}

/// What extended shapes say after their `AND`, over the arcs that they see. A reference means the shape itself here,
/// and not one that extends it: that choice was made when the shape around it was chosen.
struct Rest<'a, 'b, R> {
    check: &'b Extended<'a, R>,
    given: Option<&'b Rc<Given>>,
    /// Which expressions hold, in the order in which they were asked.
    known: RefCell<IndexMap<ShapeLabelIdx, bool>>,
}

impl<'a, 'b, R> Rest<'a, 'b, R>
where
    R: NeighsRDF + QueryRDF,
{
    fn new(check: &'b Extended<'a, R>, given: Option<&'b Rc<Given>>) -> Self {
        Rest {
            check,
            given,
            known: RefCell::default(),
        }
    }

    /// Gives the reasons only once for each expression: written out each time, they could double with every level.
    fn check(&self, idx: &ShapeLabelIdx) -> Result<ValidationResult> {
        if let Some(holds) = self.known.borrow().get(idx) {
            return if *holds {
                Ok(Either::Right(Vec::new()))
            } else {
                fail(ValidatorError::ShapeRefFailed {
                    node: Box::new(self.check.node.clone()),
                    idx: *idx,
                    errors: ValidatorErrors::new(Vec::new()),
                })
            };
        }
        let is_same = |other: &Option<Rc<Given>>| match (self.given, other) {
            (Some(given), Some(other)) => given.is_same(other),
            (given, other) => given.is_none() && other.is_none(),
        };
        if self
            .check
            .under_way
            .borrow()
            .get(idx)
            .is_some_and(|all| all.iter().any(is_same))
        {
            return Ok(Either::Right(Vec::new()));
        }
        self.check
            .under_way
            .borrow_mut()
            .entry(*idx)
            .or_default()
            .push(self.given.cloned());
        let (at, _) = self.known.borrow_mut().insert_full(*idx, true);
        let result = prove_deeper(|| self.expression(idx));
        if let Some(all) = self.check.under_way.borrow_mut().get_mut(idx) {
            all.pop();
        }
        if matches!(result, Ok(Either::Left(_))) {
            // What held may have held only because this did
            let mut known = self.known.borrow_mut();
            let later = known.split_off(at);
            known.extend(later.into_iter().filter(|(_, holds)| !holds));
            known.insert(*idx, false);
        }
        result
    }

    fn expression(&self, idx: &ShapeLabelIdx) -> Result<ValidationResult> {
        let Extended {
            engine,
            node,
            schema,
            rdf,
            typing,
            ..
        } = *self.check;
        let se = self
            .check
            .expression(idx)
            .ok_or(ValidatorError::ShapeExprNotFound { idx: *idx })?;
        match se {
            ShapeExpr::Shape(shape) if shape.extends().is_empty() => {
                engine.check_node_shape(idx, node, shape, schema, rdf, self.given.map(Rc::as_ref), typing)
            },
            ShapeExpr::Shape(shape) => self.check.check(idx, shape, self.given),
            ShapeExpr::ShapeNot { expr } => match self.check(expr)? {
                Either::Left(errors) => pass(Reason::ShapeNot {
                    node: node.clone(),
                    shape_expr: se.clone(),
                    errors_evidences: ValidatorErrors::new(errors),
                }),
                Either::Right(reasons) => fail(ValidatorError::ShapeNotError {
                    node: Box::new(node.clone()),
                    shape_expr: Box::new(se.clone()),
                    reasons: Reasons::new(reasons),
                }),
            },
            ShapeExpr::ShapeAnd { exprs } => {
                let mut reasons = Vec::new();
                for expr in exprs {
                    match self.check(expr)? {
                        Either::Left(errors) => return Ok(Either::Left(errors)),
                        Either::Right(more) => reasons.extend(more),
                    }
                }
                Ok(Either::Right(reasons))
            },
            ShapeExpr::ShapeOr { exprs } => {
                let mut errors = Vec::new();
                for expr in exprs {
                    match self.check(expr)? {
                        Either::Left(more) => errors.extend(more),
                        reasons => return Ok(reasons),
                    }
                }
                Ok(Either::Left(errors))
            },
            ShapeExpr::Ref { idx } => self.check(idx),
            ShapeExpr::NodeConstraint(_) | ShapeExpr::External {} | ShapeExpr::Empty => {
                engine.check_node_shape_expr(idx, node, se, schema, rdf, typing)
            },
        }
    }
}
