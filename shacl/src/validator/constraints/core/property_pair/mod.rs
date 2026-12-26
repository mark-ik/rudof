mod disjoint;
mod equals;
mod less_than;
mod less_than_or_equals;
mod subset_of;

use crate::error::ValidationError;
use crate::validator::constraints::Reporter;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

/// A check whether `path` leads from a focus node to a node.
///
/// The value nodes of a focus node come one after the other, so it follows the path once for each focus node.
fn leads_to<S: NeighsRDF>(store: &S, path: &SHACLPath) -> impl Fn(&S::Term, &S::Term) -> Result<bool, ValidationError> {
    let last: RefCell<Option<(S::Term, HashSet<S::Term>)>> = RefCell::new(None);
    move |focus, node| {
        let mut last = last.borrow_mut();
        if last.as_ref().is_none_or(|(of, _)| of != focus) {
            *last = Some((focus.clone(), store.objects_for_shacl_path(focus, path)?));
        }
        Ok(last.as_ref().is_some_and(|(_, nodes)| nodes.contains(node)))
    }
}

/// Adds a result for each pair of a value node and a node that `path` leads to if `accepts` refuses their
/// order, or if they have none.
fn validate_order<S: NeighsRDF>(
    report: &Reporter<'_>,
    store: &S,
    value_nodes: &ValueNodes<S>,
    path: &SHACLPath,
    accepts: fn(Ordering) -> bool,
    relation: &str,
) -> Result<ValidationOutcome, ValidationError> {
    let mut outcome = ValidationOutcome::new();
    for (focus, nodes) in value_nodes.iter() {
        let others = store.objects_for_shacl_path(focus, path)?;
        let others: Vec<_> = others
            .iter()
            .map(|other| (other, S::term_as_sliteral(other).ok()))
            .collect();
        let focus = Arc::new(S::term_as_object(focus)?);
        for node in nodes.iter() {
            let literal = S::term_as_sliteral(node).ok();
            let value = S::term_as_object(node)?;
            let mut conforms = true;
            for (other, other_literal) in &others {
                value_nodes.check_limits(report.shape, &outcome)?;
                let order = literal
                    .as_ref()
                    .zip(other_literal.as_ref())
                    .and_then(|(a, b)| a.compare_values(b));
                if order.is_some_and(accepts) {
                    continue;
                }
                conforms = false;
                let relation = if order.is_some() { relation } else { "comparable with" };
                let message = format!("{node} is not {relation} {other}");
                outcome.push_violation(report.result(focus.clone(), Some(value.clone()), message));
            }
            if conforms {
                outcome.push_evidence(report.evidence(focus.clone(), Some(value)));
            }
        }
    }
    Ok(outcome)
}
