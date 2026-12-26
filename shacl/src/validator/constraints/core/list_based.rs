//! The constraints on value nodes that are SHACL lists: <https://www.w3.org/TR/shacl12-core/#core-components-lists>

use crate::error::ValidationError;
use crate::ir::components::{MaxListLength, MemberShape, MinListLength, UniqueMembers};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::validator::constraints::{Reporter, Validator, failed_checks};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::RdfVocab;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashSet;
use std::fmt::Debug;
use std::sync::Arc;

impl<S: NeighsRDF + Debug> Validator<S> for MemberShape {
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
        let report = Reporter::new(component, shape, maybe_path);
        let member_shape = shapes_graph.get_shape_from_idx_e(self.shape())?;
        validate_lists(&report, store, value_nodes, |_, members| {
            let mut details = Vec::new();
            let mut seen = HashSet::new();
            for member in members.iter().filter(|member| seen.insert(*member)) {
                details.extend(failed_checks(member, member_shape, shape, store, engine, shapes_graph)?);
            }
            let details: Vec<_> = details.into_iter().flatten().collect();
            Ok((!details.is_empty()).then(|| {
                let message = format!(
                    "The list has members that do not conform to the shape {}",
                    member_shape.id()
                );
                (message, details)
            }))
        })
    }
}

impl<S: NeighsRDF + Debug> Validator<S> for MinListLength {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let report = Reporter::new(component, shape, maybe_path);
        let min = self.min_list_length();
        validate_lists(&report, store, value_nodes, |_, members| {
            let len = members.len();
            Ok((len < min).then(|| (format!("The list has {len} members, and needs at least {min}"), vec![])))
        })
    }
}

impl<S: NeighsRDF + Debug> Validator<S> for MaxListLength {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let report = Reporter::new(component, shape, maybe_path);
        let max = self.max_list_length();
        validate_lists(&report, store, value_nodes, |_, members| {
            let len = members.len();
            Ok((len > max).then(|| {
                (
                    format!("The list has {len} members, and can have at most {max}"),
                    vec![],
                )
            }))
        })
    }
}

impl<S: NeighsRDF + Debug> Validator<S> for UniqueMembers {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let report = Reporter::new(component, shape, maybe_path);
        validate_lists(&report, store, value_nodes, |focus, members| {
            if !self.unique_members() {
                return Ok(None);
            }
            let mut seen = HashSet::new();
            let mut repeated = HashSet::new();
            let mut details = Vec::new();
            for member in members {
                if !seen.insert(member) && repeated.insert(member) {
                    let value = Some(S::term_as_object(member)?);
                    let message = format!("{member} is in the list more than once");
                    details.push(report.result(focus.clone(), value, message));
                }
            }
            Ok((!details.is_empty()).then(|| ("The list has a member more than once".to_owned(), details)))
        })
    }
}

/// The message and the details of the result for a list, or `None` if it satisfies the constraint.
type Refusal = Option<(String, Vec<ValidationResult>)>;

/// Adds a result for each value node that is not a SHACL list, or that `check` refuses for its members.
fn validate_lists<S: NeighsRDF>(
    report: &Reporter<'_>,
    store: &S,
    value_nodes: &ValueNodes<S>,
    mut check: impl FnMut(&Arc<Object>, &[S::Term]) -> Result<Refusal, ValidationError>,
) -> Result<ValidationOutcome, ValidationError> {
    let mut outcome = ValidationOutcome::new();
    for (focus, nodes) in value_nodes.iter() {
        let focus = Arc::new(S::term_as_object(focus)?);
        for node in nodes.iter() {
            value_nodes.check_limits(report.shape, &outcome)?;
            let refused = match list_members(store, node)? {
                Some(members) => check(&focus, &members)?,
                None => Some(("The value is not a SHACL list".to_owned(), vec![])),
            };
            let value = Some(S::term_as_object(node)?);
            match refused {
                Some((message, details)) => {
                    outcome.push_violation(report.result(focus.clone(), value, message).with_details(details));
                },
                None => outcome.push_evidence(report.evidence(focus.clone(), value)),
            }
        }
    }
    Ok(outcome)
}

/// The members of `node`, or `None` if it is not a SHACL list: <https://www.w3.org/TR/shacl12-core/#dfn-shacl-list>
fn list_members<S: NeighsRDF>(store: &S, node: &S::Term) -> Result<Option<Vec<S::Term>>, ValidationError> {
    let first: S::IRI = RdfVocab::rdf_first().into();
    let rest: S::IRI = RdfVocab::rdf_rest().into();
    let nil: S::Term = RdfVocab::rdf_nil().into();

    let mut members = Vec::new();
    let mut seen = HashSet::new();
    let mut cell = node.clone();
    while S::term_as_subject(&cell).is_ok() && seen.insert(cell.clone()) {
        let mut firsts = store.objects_for(&cell, &first)?.into_iter();
        let mut rests = store.objects_for(&cell, &rest)?.into_iter();
        match (firsts.next(), rests.next()) {
            (None, None) if cell == nil => return Ok(Some(members)),
            (Some(member), Some(next)) if firsts.next().is_none() && rests.next().is_none() => {
                members.push(member);
                cell = next;
            },
            _ => return Ok(None),
        }
    }
    Ok(None)
}
