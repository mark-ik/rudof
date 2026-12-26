use crate::error::ValidationError;
use crate::ir::{IRComponent, IRNodeExpr, IRSchema, IRShape, Scope, ShapeLabelIdx, node_expr_is_true};
use crate::types::{ConstraintIdx, Overrides};
use crate::validator::constraints::failed_checks;
use crate::validator::engine::Engine;
use crate::validator::engine::focus_nodes_ops::{FocusNodesOps, named_shapes};
use crate::validator::engine::value_nodes_ops::ValueNodesOps;
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::recursion::{cut_outcome, failed_outcome};
use crate::validator::report::{Evidence, ValidationOutcome};
use crate::validator::subgraph::SubgraphTracker;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, Rdf};
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::sync::Arc;

/// Validate RDF data using SHACL
pub trait Validate<RDF: Rdf> {
    fn validate(
        &self,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        targets: Option<&FocusNodes<RDF>>,
        source_shape: Option<&IRShape>, // TODO - Review if this is needed since its probably the same as self
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError>;
}

impl<RDF: NeighsRDF + Debug> Validate<RDF> for IRShape {
    fn validate(
        &self,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        targets: Option<&FocusNodes<RDF>>,
        source_shape: Option<&IRShape>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        match runner.subgraph_tracker().cloned() {
            Some(tracker) => self.validate_tracked(store, runner, targets, source_shape, shapes_graph, &tracker),
            None => self.validate_untracked(store, runner, targets, source_shape, shapes_graph),
        }
    }
}

impl IRShape {
    fn validate_untracked<RDF: NeighsRDF + Debug>(
        &self,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        targets: Option<&FocusNodes<RDF>>,
        source_shape: Option<&IRShape>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        crate::with_stack(|| {
            let depth = runner.recursion().depth();
            let outcome = self.validate_shape(store, runner, targets, source_shape, shapes_graph);
            // Its nodes are no longer "in progress", even after an error
            runner.recursion().abandon(depth);
            outcome
        })
    }

    /// Validates the focus nodes one by one, telling `tracker` which
    /// `(focus node, shape)` pair each read belongs to and whether it
    /// conforms (see [`crate::validator::subgraph`]). Validating them in one
    /// batch would mix the reads of all of them.
    fn validate_tracked<RDF: NeighsRDF + Debug>(
        &self,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        targets: Option<&FocusNodes<RDF>>,
        source_shape: Option<&IRShape>,
        shapes_graph: &IRSchema,
        tracker: &SubgraphTracker,
    ) -> Result<ValidationOutcome, ValidationError> {
        // A shape with no index is not cached: its reads belong to the pair that uses it
        let Some(idx) = shapes_graph.get_idx(self.id()).copied() else {
            return self.validate_untracked(store, runner, targets, source_shape, shapes_graph);
        };
        let selected;
        let focus_nodes = if let Some(targets) = targets {
            targets
        } else {
            let at_top_level = tracker.at_top_level();
            if at_top_level {
                tracker.begin_targets(idx);
            }
            let nodes = self.focus_nodes(store, runner, shapes_graph);
            if at_top_level {
                tracker.end_targets();
            }
            selected = nodes?;
            &selected
        };
        let mut outcome = ValidationOutcome::new();
        for node in focus_nodes.iter() {
            let Ok(object) = RDF::term_as_object(node) else {
                outcome.extend(self.validate_untracked(
                    store,
                    runner,
                    Some(&FocusNodes::single(node.clone())),
                    source_shape,
                    shapes_graph,
                )?);
                continue;
            };
            tracker.enter((object, idx));
            let node_outcome = self.validate_untracked(
                store,
                runner,
                Some(&FocusNodes::single(node.clone())),
                source_shape,
                shapes_graph,
            );
            match node_outcome {
                Ok(node_outcome) => {
                    tracker.exit(runner.conforms(&node_outcome));
                    outcome.extend(node_outcome);
                },
                Err(e) => {
                    // Only this pair, as sh:someValue goes on with the next value node
                    tracker.exit(false);
                    return Err(e);
                },
            }
        }
        Ok(outcome)
    }

    fn validate_shape<RDF: NeighsRDF + Debug>(
        &self,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        targets: Option<&FocusNodes<RDF>>,
        source_shape: Option<&IRShape>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let in_property = runner.recursion().is_in_property();

        // Get focus nodes
        let focus_nodes = match targets {
            None => &self.focus_nodes(store, runner, shapes_graph)?,
            Some(targets) => targets,
        };

        // Resolve the ShapeLabelIdx for the current shape (used for memoization)
        let idx = shapes_graph.get_idx(self.id());

        // Skips validation if the shape is deactivated.
        let deactivated = self.deactivated().map(std::slice::from_ref).unwrap_or_default();
        let key = idx.map(|idx| (*idx, None));
        let focus_nodes = &match deactivated {
            [] => focus_nodes.clone(),
            _ => active_focus_nodes(deactivated, key, store, runner, focus_nodes.iter(), shapes_graph)?
                .into_iter()
                .collect(),
        };
        if focus_nodes.is_empty() {
            return Ok(ValidationOutcome::new());
        }

        // Check the cache: filter out focus nodes that have already been validated
        // and collect their cached outcome. Focus nodes that are already being
        // validated further up this engine's own call stack (a recursive shape
        // reference) are cut with the default outcome for the configured
        // recursion semantics instead of recursing forever — see
        // `crate::validator::recursion`.
        let mut cached_outcome = ValidationOutcome::new();
        // The results, details and evidences that this call holds, as max_results counts them
        let mut held = 0;
        // Multi-node calls only ever occur for a *batch* of independent
        // targets (this shape's own top-level targets, or the nodes of a
        // node expression) — siblings, not ancestors of each other. Only a
        // single-node call represents one specific node's own place on the
        // recursive-descent path, so only those are chain-eligible: a
        // sibling batch must never poison another sibling by making it look
        // like an ancestor just because they're being resolved together.
        // Every *nested* recursive call in this crate targets exactly one
        // node (`FocusNodes::single`), so this doesn't weaken cycle
        // detection — it just avoids false positives at the batch root.
        let single_node_call = focus_nodes.len() == 1;
        let uncached_focus_nodes = if let Some(idx) = idx {
            let mut uncached = Vec::new();
            let mut last_pair = None;
            let only_conformance = !runner.recursion().is_for_results(in_property);
            for fnode in focus_nodes.iter() {
                runner.check_stop()?;
                let node_object = RDF::term_as_object(fnode);
                let Ok(obj) = node_object else {
                    uncached.push(fnode.clone());
                    continue;
                };
                let verdict = only_conformance.then(|| runner.verdict(&obj, *idx)).flatten();
                if let Some(conforms) = verdict {
                    if !conforms {
                        let disallows = runner.edition_rules().disallows;
                        cached_outcome.extend(failed_outcome(self, &obj, &disallows));
                    }
                    continue;
                }
                if let Some(outcome) = runner.get_cached_outcome(&obj, *idx) {
                    check_max_results(self, &mut held, &outcome, runner)?;
                    cached_outcome.extend(outcome);
                    continue;
                }
                let pair = (obj, *idx);
                if let Some(outcome) = runner.recursion().known(&pair, in_property) {
                    check_max_results(self, &mut held, &outcome, runner)?;
                    cached_outcome.extend(outcome);
                    continue;
                }
                if runner.recursion().is_open(&pair) {
                    let disallows = runner.edition_rules().disallows;
                    let outcome = cut_outcome(runner.recursion_semantics(), self, &pair.0, &disallows);
                    let outcome = kept(outcome, runner);
                    let conforms = runner.conforms(&outcome);
                    runner.recursion().assume(&pair, conforms, in_property);
                    cached_outcome.extend(outcome);
                    continue;
                }
                uncached.push(fnode.clone());
                last_pair = Some(pair);
            }
            if !uncached.is_empty() {
                let pair = last_pair.filter(|_| single_node_call);
                runner.recursion().enter(pair, in_property);
            }
            FocusNodes::from_iter(uncached)
        } else {
            focus_nodes.clone()
        };

        // Checked in the recursion chain, as a condition can refer to this shape
        let uncached_focus_nodes = self.meeting_conditions(uncached_focus_nodes, store, runner, shapes_graph)?;

        // If all focus nodes were cached (or cut as recursive references), return early
        if uncached_focus_nodes.is_empty() {
            return Ok(cached_outcome);
        }

        // ValueNodes = set of nodes that are going to be used during validation
        // This set of nodes is obtained from the set of (uncached) focus nodes
        let value_nodes = self.value_nodes(store, &uncached_focus_nodes, runner, shapes_graph)?;
        let value_nodes = value_nodes.with_limits_of(runner);

        let components = self.components();

        // 3. Check each of the components
        let mut component_outcome = ValidationOutcome::new();
        for (i, component) in components.iter().enumerate() {
            let constraint = ConstraintIdx::Component(i);
            let active = self.active_value_nodes(constraint, &value_nodes, store, runner, shapes_graph)?;
            let value_nodes = active.as_ref().unwrap_or(&value_nodes);
            if value_nodes.is_empty() {
                continue;
            }
            let outcome = runner.evaluate(
                store,
                self,
                component,
                value_nodes,
                source_shape,
                self.path(),
                shapes_graph,
            )?;
            let outcome = with_declarations(kept(outcome, runner), component, self.overrides().get(constraint), self);
            check_max_results(self, &mut held, &outcome, runner)?;
            component_outcome.extend(outcome);
        }

        // After validating the constraints of the current shape, validate any nested
        // property shapes.
        //
        // Per the SHACL spec, each value node of the current shape becomes a focus node
        // for the nested property shapes:
        //   - For a NodeShape: value_nodes[F] = {F}, so nested targets == focus nodes.
        //   - For a PropertyShape (path P): value_nodes[F] = objects(F, P), so nested
        //     targets are the nodes reachable via P — NOT the original focus nodes.
        //
        // We iterate per-focus-node (not with a flattened unique set) so that multiplicity
        // is preserved: if the same value node is reached from N different focus nodes,
        // the nested property shape is invoked N times. The shared cache ensures each
        // unique (value-node, shape) pair is only truly validated once; subsequent
        // invocations for the same pair return the cached outcome, correctly producing
        // one violation entry per path that led to the offending node.
        //
        // A nested call reports the nodes that it reaches further down as focus nodes.
        // So the outcome returned by `shape.validate` can't be safely re-bucketed below
        // by matching each violation's own `focus_node()` against `orig` — instead we
        // attribute the *entire* returned outcome to `orig`, since that's exactly the
        // node this loop iteration validated on this shape's behalf.
        let mut nested_by_focus: HashMap<Object, ValidationOutcome> = HashMap::new();
        for (i, ps) in self.property_shapes().iter().enumerate() {
            let shape = shapes_graph.get_shape_from_idx_e(ps)?;
            let constraint = ConstraintIdx::Property(i);
            let active = self.active_value_nodes(constraint, &value_nodes, store, runner, shapes_graph)?;
            for (orig, vn) in active.as_ref().unwrap_or(&value_nodes).iter() {
                let outcome = nested_by_focus.entry(RDF::term_as_object(orig)?).or_default();
                // One call per value node, so that each one joins the recursion chain
                for node in vn.iter() {
                    let node = FocusNodes::single(node.clone());
                    runner.recursion().go_into_property();
                    let nested = shape.validate(store, runner, Some(&node), Some(self), shapes_graph)?;
                    // Results are kept once per path to a node, so they can double at each level
                    check_max_results(self, &mut held, &nested, runner)?;
                    outcome.extend(nested);
                }
            }
        }

        // There can be very many of them, and from here on only the results count
        drop(value_nodes);

        // Record new outcome in the cache per focus node
        let mut shape_evidences = Vec::new();
        if let Some(idx) = idx {
            // Group violations/evidences by focus node in O(M), then record each in O(1)
            let mut by_focus: HashMap<Object, ValidationOutcome> = uncached_focus_nodes
                .iter()
                .filter_map(|n| RDF::term_as_object(n).ok())
                .map(|obj| (obj, ValidationOutcome::new()))
                .collect();
            // `component_outcome`'s violations/evidences always report one of
            // `uncached_focus_nodes` verbatim as their focus (`evaluate()` derives
            // it directly from this shape's own value-node pairing), so matching by
            // `focus_node()` is safe here.
            for v in component_outcome.violations() {
                runner.check_stop()?;
                if let Some(bucket) = by_focus.get_mut(v.focus_node()) {
                    bucket.push_violation(v.clone());
                }
            }
            for e in component_outcome.evidences() {
                if let Some(bucket) = by_focus.get_mut(e.focus_node()) {
                    bucket.push_evidence(e.clone());
                }
            }

            // Nested property-shape / reifier-shape outcomes are attributed
            // directly to the node this frame validated them on behalf of
            // (see comment above `nested_by_focus`), not by matching
            // `focus_node()` — their own violations may correctly report a
            // different, more specific node (e.g. a value node reached via a
            // path, or a reifier node) as their focus, which would otherwise
            // never match a key here and get silently dropped from this
            // node's bucket, wrongly making it look like it conforms.
            for (node_object, nested_outcome) in &nested_by_focus {
                if let Some(bucket) = by_focus.get_mut(node_object) {
                    bucket.extend(nested_outcome.clone());
                }
            }

            // A node's per-constraint evidence (pushed above, one per
            // `sh:datatype`/`sh:minCount`/etc.) doesn't by itself say
            // anything about the *shape* as a whole. For a shape with its
            // own targets — i.e. one a user actually validates data
            // against, as opposed to an internal, target-less property
            // shape — also record one top-level evidence per conforming
            // focus node, so e.g. ":e conforms to :PersonShape" shows up
            // even though ":e" has no violations (and possibly no other
            // evidence at all, if none of its constraints happened to
            // iterate any value).
            if runner.retention().store_evidences && self.has_targets(&*named_shapes(store, runner)?) {
                for (node_object, node_outcome) in by_focus.iter_mut() {
                    if runner.conforms(node_outcome) {
                        let evidence = Evidence::new_shape(node_object.clone(), self.id().clone());
                        node_outcome.push_evidence(evidence.clone());
                        shape_evidences.push(evidence);
                    }
                }
            }

            let outcomes = by_focus.into_iter().map(|(node, outcome)| {
                let conforms = runner.conforms(&outcome);
                ((node, *idx), outcome, conforms)
            });
            let outcomes = outcomes.collect();
            let Some(settled) = runner.recursion().exit(outcomes) else {
                runner.recursion().go_into_property();
                return self.validate_shape(store, runner, Some(focus_nodes), source_shape, shapes_graph);
            };
            for ((node_object, idx), node_outcome) in settled {
                runner.record_validation(node_object, idx, node_outcome);
            }
        }

        // Merge cached outcome with newly computed outcome
        cached_outcome.extend(component_outcome);
        for outcome in nested_by_focus.into_values() {
            cached_outcome.extend(outcome);
        }
        for evidence in shape_evidences {
            cached_outcome.push_evidence(evidence);
        }
        // Counted whole, with the cut references, reifier shapes and shape-level evidences
        check_max_results(self, &mut 0, &cached_outcome, runner)?;
        Ok(cached_outcome)
    }

    /// The focus nodes that conform to all the conditions of the shape, which is ignored for the others.
    fn meeting_conditions<RDF: NeighsRDF + Debug>(
        &self,
        focus_nodes: FocusNodes<RDF>,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        shapes_graph: &IRSchema,
    ) -> Result<FocusNodes<RDF>, ValidationError> {
        if self.conditions().is_empty() {
            return Ok(focus_nodes);
        }
        let mut meeting = Vec::new();
        for node in focus_nodes.iter() {
            let mut conforms = true;
            // Each one, as a condition that cannot be checked is a failure even if another is not met
            for condition in self.conditions() {
                let condition = shapes_graph.get_shape_from_idx_e(condition)?;
                conforms &= failed_checks(node, condition, self, store, runner, shapes_graph)?.is_none();
            }
            if conforms {
                meeting.push(node.clone());
            }
        }
        Ok(FocusNodes::from_iter(meeting))
    }

    /// The focus nodes of `value_nodes` that `constraint` is active for, with their value nodes, or
    /// `None` if it is active for all of them.
    fn active_value_nodes<RDF: NeighsRDF + Debug>(
        &self,
        constraint: ConstraintIdx,
        value_nodes: &ValueNodes<RDF>,
        store: &RDF,
        runner: &mut dyn Engine<RDF>,
        shapes_graph: &IRSchema,
    ) -> Result<Option<ValueNodes<RDF>>, ValidationError> {
        let deactivated = match self.overrides().get(constraint) {
            Some(overrides) if !overrides.deactivated.is_empty() => &overrides.deactivated,
            _ => return Ok(None),
        };
        let key = shapes_graph.get_idx(self.id()).map(|idx| (*idx, Some(constraint)));
        let focus_nodes = value_nodes.iter().map(|(focus, _)| focus);
        let active = active_focus_nodes(deactivated, key, store, runner, focus_nodes, shapes_graph)?;
        let active = value_nodes.iter().filter(|(focus, _)| active.contains(*focus));
        let active: ValueNodes<RDF> = active.map(|(focus, nodes)| (focus.clone(), nodes.clone())).collect();
        Ok(Some(active.with_limits_of(runner)))
    }
}

/// Gives the results of `component` the severity that `overrides` declares, and the messages that
/// `overrides` or else `shape` declares.
fn with_declarations(
    outcome: ValidationOutcome,
    component: &IRComponent,
    overrides: Option<&Overrides<IRNodeExpr>>,
    shape: &IRShape,
) -> ValidationOutcome {
    let severity = overrides.and_then(|o| o.severity.as_ref());
    let message = overrides.and_then(|o| o.message.as_ref()).or(shape.message());
    if severity.is_none() && message.is_none() {
        return outcome;
    }
    // The messages of a SPARQL query, constraint or validator come first
    let has_own_messages = matches!(component, IRComponent::BasicSparql(_));
    let message = message.cloned().map(Arc::new);
    let (violations, evidences) = outcome.into_parts();
    let violations = violations.into_iter().map(|mut result| {
        if let Some(message) = &message
            && (!has_own_messages || result.message().is_empty())
        {
            result = result.with_message(message.clone());
        }
        match severity {
            Some(severity) => result.with_severity(severity.clone()),
            None => result,
        }
    });
    ValidationOutcome::from_parts(violations.collect(), evidences)
}

/// Drops the evidences of `outcome` unless the report keeps them, as nothing else reads them.
fn kept<RDF: NeighsRDF>(outcome: ValidationOutcome, runner: &dyn Engine<RDF>) -> ValidationOutcome {
    if runner.retention().store_evidences {
        outcome
    } else {
        ValidationOutcome::from_violations(outcome.into_parts().0)
    }
}

/// Adds the results of `outcome`, with their details, and its evidences to `held`, and fails once
/// that is more than the engine's `max_results`.
fn check_max_results<RDF: NeighsRDF>(
    shape: &IRShape,
    held: &mut usize,
    outcome: &ValidationOutcome,
    runner: &dyn Engine<RDF>,
) -> Result<(), ValidationError> {
    let Some(max) = runner.retention().max_results else {
        return Ok(());
    };
    let results: usize = outcome.violations().iter().map(|v| 1 + v.details().len()).sum();
    *held += results + outcome.evidences().len();
    if *held > max {
        return Err(ValidationError::TooManyResults(shape.id().to_string(), max));
    }
    Ok(())
}

/// The nodes of `focus_nodes` for which none of `deactivated`, the values of a `sh:deactivated`, is true.
/// `key` names the shape or constraint that has them.
pub(crate) fn active_focus_nodes<'n, RDF: NeighsRDF + Debug>(
    deactivated: &[IRNodeExpr],
    key: Option<(ShapeLabelIdx, Option<ConstraintIdx>)>,
    store: &RDF,
    runner: &mut dyn Engine<RDF>,
    focus_nodes: impl Iterator<Item = &'n RDF::Term>,
    shapes_graph: &IRSchema,
) -> Result<HashSet<RDF::Term>, ValidationError>
where
    RDF::Term: 'n,
{
    // An expression that does not read the focus node, such as one over shnex:nodesMatching, which
    // lists all the nodes of the graph, has one value for the whole run, so it is evaluated once
    let shared = key.filter(|_| !deactivated.iter().any(IRNodeExpr::reads_focus));

    // The shape may be validated for the shnex:nodesMatching of an expression being evaluated,
    // whose step count is put back after the ones counted here
    let outer_steps = runner.node_expr_state().steps;
    let mut active = HashSet::new();
    let mut failed = None;
    for node in focus_nodes {
        let known = shared.and_then(|key| runner.node_expr_state().deactivated.get(&key).copied());
        let off = known.map_or_else(
            || {
                deactivated.iter().try_fold(false, |off, expr| {
                    runner.node_expr_state().steps = 0;
                    let values = expr.evaluate(store, Some(node), &Scope::default(), runner, shapes_graph)?;
                    Ok(off || node_expr_is_true::<RDF>(&values))
                })
            },
            Ok,
        );
        match off {
            Ok(off) => {
                if let Some(key) = shared {
                    runner.node_expr_state().deactivated.insert(key, off);
                }
                if !off {
                    active.insert(node.clone());
                }
            },
            Err(e) => {
                failed = Some(e);
                break;
            },
        }
    }
    runner.node_expr_state().steps = outer_steps;
    match failed {
        Some(e) => Err(e),
        None => Ok(active),
    }
}
