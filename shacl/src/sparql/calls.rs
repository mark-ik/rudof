//! Queries that call the functions that a shapes graph defines.
//!
//! See <https://www.w3.org/TR/shacl12-sparql/#sparql-functions-evaluation>.
//!
//! A query engine only takes functions that own what they read, so none that reads the data. That is
//! why a query runs until each call that it makes has a value: after each run, the calls that had none
//! are evaluated.

use super::PreboundQuery;
use crate::error::{IRError, NodeExprEvalError, ValidationError};
use crate::ir::{IRSchema, Scope};
use crate::rdf::terms::{from_oxrdf, to_oxrdf};
use crate::validator::engine::Engine;
use indexmap::IndexSet;
use oxrdf::{NamedNode, Term};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::NeighsRDF;
use rudof_rdf::rdf_core::query::{QueryFunction, QueryRDF, QuerySolutions};
use spargebra::Query;
use std::collections::HashMap;
use std::fmt::Debug;
use std::mem::take;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The most times that a query runs. It only gets close if it stops at the first call without a
/// value, as `FILTER NOT EXISTS` can, or if it calls a function with random arguments.
const MAX_RUNS: usize = 10_000;

/// Stands for an optional argument that is an error, and so unbound.
pub(super) const UNBOUND: &str = "urn:rudof:shacl:unbound";

/// A function and its arguments.
type Call = (IriS, Vec<Option<Term>>);

#[derive(Default)]
struct Calls {
    /// The value of each call, or `None` for an error.
    values: HashMap<Call, Option<Term>>,
    /// The calls of this run that have no value yet, in the order of the first time.
    missing: IndexSet<Call>,
}

impl PreboundQuery {
    /// The solutions of a SELECT query with each variable of `bindings` pre-bound to its term.
    pub(crate) fn select<S: QueryRDF + NeighsRDF + Debug>(
        &self,
        bindings: &[(&str, Term)],
        store: &S,
        engine: &mut dyn Engine<S>,
        ir: &IRSchema,
    ) -> Result<QuerySolutions<S>, IRError> {
        self.run(bindings, store, engine, ir, S::query_select_algebra, S::query_select)
    }

    /// The answer of an ASK query with each variable of `bindings` pre-bound to its term.
    pub(crate) fn ask<S: QueryRDF + NeighsRDF + Debug>(
        &self,
        bindings: &[(&str, Term)],
        store: &S,
        engine: &mut dyn Engine<S>,
        ir: &IRSchema,
    ) -> Result<bool, IRError> {
        self.run(bindings, store, engine, ir, S::query_ask_algebra, S::query_ask)
    }

    /// The values of the first variable that a SELECT query projects, in the order of its solutions.
    pub(crate) fn values<S: QueryRDF + NeighsRDF + Debug>(
        &self,
        bindings: &[(&str, Term)],
        store: &S,
        engine: &mut dyn Engine<S>,
        ir: &IRSchema,
    ) -> Result<Vec<S::Term>, IRError> {
        let solutions = self.select(bindings, store, engine, ir)?;
        // An unbound value is no value
        let values = solutions.iter().filter_map(|solution| solution.find_solution(0_usize));
        Ok(values.cloned().collect())
    }

    fn run<S: QueryRDF + NeighsRDF + Debug, T>(
        &self,
        bindings: &[(&str, Term)],
        store: &S,
        engine: &mut dyn Engine<S>,
        ir: &IRSchema,
        run_parsed: impl Fn(&S, &Query, &[(NamedNode, QueryFunction)]) -> Option<Result<T, S::Err>>,
        run_text: impl Fn(&S, &str) -> Result<T, S::Err>,
    ) -> Result<T, IRError> {
        let failed = |error: S::Err| match self.is_ask() {
            true => ValidationError::ask_query_error::<S>(error),
            false => ValidationError::select_query_error::<S>(error),
        };
        let (query, mut functions) = self.bind(bindings)?;
        let calls = Arc::new(Mutex::new(Calls::default()));
        for function in self.functions() {
            functions.push((function.named_node().clone(), look_up(function, &calls)));
        }
        let mut asked = IndexSet::new();
        for _ in 0..MAX_RUNS {
            let result = match run_parsed(store, &query, &functions) {
                Some(result) => result.map_err(failed)?,
                None if functions.is_empty() => return Ok(run_text(store, &query.to_string()).map_err(failed)?),
                None => {
                    return Err(ValidationError::QueryError(
                        "this data only answers the text of a query, which cannot bind a blank node or call a function \
                         of the shapes graph"
                            .to_owned(),
                    )
                    .into());
                },
            };
            let missing = take(&mut lock(&calls).missing);
            if missing.is_empty() {
                return Ok(result);
            }
            for (index, call) in missing.iter().enumerate() {
                // Only the first one is certain to be made. Its value can spare the query the others,
                // which can be calls without an end, so these have to be missing again
                let certain = index == 0;
                if !certain && !asked.contains(call) {
                    continue;
                }
                let steps = engine.node_expr_state().steps;
                match evaluate(call, store, engine, ir) {
                    Ok(value) => {
                        lock(&calls).values.insert(call.clone(), value);
                    },
                    Err(error) if certain => return Err(error),
                    Err(_) => engine.node_expr_state().steps = steps,
                }
            }
            asked = missing;
        }
        Err(ValidationError::QueryError(format!(
            "after {MAX_RUNS} runs, the query still calls functions of the shapes graph with other arguments, \
             which are probably random"
        ))
        .into())
    }
}

/// A function that looks up its calls, and takes note of those that are not there.
fn look_up(function: &IriS, calls: &Arc<Mutex<Calls>>) -> QueryFunction {
    let (function, calls) = (function.clone(), Arc::clone(calls));
    Arc::new(move |arguments| {
        // A blank node is not a constant node expression
        if arguments.iter().any(Term::is_blank_node) {
            return None;
        }
        let is_bound = |term: &Term| !matches!(term, Term::NamedNode(name) if name.as_str() == UNBOUND);
        let arguments = arguments.iter().map(|term| is_bound(term).then(|| term.clone()));
        let call = (function.clone(), arguments.collect());
        let mut calls = lock(&calls);
        if let Some(value) = calls.values.get(&call) {
            return value.clone();
        }
        calls.missing.insert(call);
        None
    })
}

fn lock(calls: &Mutex<Calls>) -> MutexGuard<'_, Calls> {
    calls.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The value of a call, or `None` for an error.
fn evaluate<S: NeighsRDF + Debug>(
    (function, arguments): &Call,
    store: &S,
    engine: &mut dyn Engine<S>,
    ir: &IRSchema,
) -> Result<Option<Term>, IRError> {
    let definition = ir
        .function(function)
        .ok_or_else(|| NodeExprEvalError::UnknownFunction(function.clone()))?;
    let arguments = arguments
        .iter()
        .cloned()
        .map(|term| term.map(from_oxrdf::<S>).transpose());
    let scope = Scope::Arguments(arguments.collect::<Result<_, _>>()?);
    // A query has no focus node, so the function takes that place
    let focus = S::iris_as_term(function);
    match definition.body().evaluate(store, Some(&focus), &scope, engine, ir) {
        Ok(nodes) => match nodes.as_slice() {
            [node] => Ok(Some(to_oxrdf::<S>(node)?)),
            _ => Ok(None),
        },
        Err(error) if error.is_failure() => Ok(None),
        Err(error) => Err(error),
    }
}
