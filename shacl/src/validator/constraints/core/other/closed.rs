use crate::error::ValidationError;
use crate::ir::components::Closed;
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::types::ClosedValue;
use crate::validator::constraints::{NativeValidator, Reporter};
use crate::validator::engine::Engine;
use crate::validator::nodes::ValueNodes;
use crate::validator::report::ValidationOutcome;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::RdfVocab;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::collections::HashSet;
use std::fmt::Debug;
use std::sync::Arc;

#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::BasicSparqlValidator;
#[cfg(feature = "sparql-constraints")]
use indoc::formatdoc;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::QueryRDF;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::Term;

impl<S: NeighsRDF + Debug + 'static> NativeValidator<S> for Closed {
    fn validate_native(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let report = Reporter::new(component, shape, maybe_path);
        self.check(&report, store, value_nodes, shapes_graph, |node, allowed| {
            disallowed(store, node, allowed)
        })
    }
}

#[cfg(feature = "sparql-constraints")]
impl<S: QueryRDF + NeighsRDF + Debug + 'static> BasicSparqlValidator<S> for Closed {
    fn validate_sparql(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &S,
        _: &mut dyn Engine<S>,
        value_nodes: &ValueNodes<S>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        let report = Reporter::new(component, shape, maybe_path);
        self.check(&report, store, value_nodes, shapes_graph, |node, allowed| {
            // A query cannot name a blank node
            if node.is_iri() {
                query_disallowed(store, node, allowed)
            } else {
                disallowed(store, node, allowed)
            }
        })
    }
}

/// A property of a node and one of its values.
type PropertyValue = (IriS, Option<Object>);

impl Closed {
    /// Adds a result for each property value that `disallowed` finds for a value node, given the sets of
    /// properties that it can have.
    fn check<S: NeighsRDF>(
        &self,
        report: &Reporter<'_>,
        store: &S,
        value_nodes: &ValueNodes<S>,
        shapes_graph: &IRSchema,
        disallowed: impl Fn(&S::Term, &[&HashSet<IriS>]) -> Result<Vec<PropertyValue>, ValidationError>,
    ) -> Result<ValidationOutcome, ValidationError> {
        let mut outcome = ValidationOutcome::new();
        if !self.is_closed() {
            return Ok(outcome);
        }
        let of_shape = report.shape.allowed_properties();
        let rdf_type: S::IRI = RdfVocab::rdf_type().into();
        for (focus, nodes) in value_nodes.iter() {
            let focus = Arc::new(S::term_as_object(focus)?);
            for node in nodes.iter() {
                let mut found = Vec::new();
                if S::term_as_subject(node).is_ok() {
                    let mut allowed = vec![&of_shape];
                    if self.closed() == ClosedValue::ByTypes {
                        for class in store.objects_for(node, &rdf_type)? {
                            allowed.extend(shapes_graph.type_properties().of(&S::term_as_object(&class)?));
                        }
                    }
                    found = disallowed(node, &allowed)?;
                }
                if found.is_empty() {
                    outcome.push_evidence(report.evidence(focus.clone(), Some(S::term_as_object(node)?)));
                }
                for (property, value) in found {
                    value_nodes.check_limits(report.shape, &outcome)?;
                    let message = format!("{node} has a value for {property}, which the shape does not allow");
                    let result = report.result(focus.clone(), value, message);
                    outcome.push_violation(result.with_path(Some(SHACLPath::iri(property))));
                }
            }
        }
        Ok(outcome)
    }
}

/// The property values of `node` for the properties that are in none of the `allowed` sets.
fn disallowed<S: NeighsRDF>(
    store: &S,
    node: &S::Term,
    allowed: &[&HashSet<IriS>],
) -> Result<Vec<PropertyValue>, ValidationError> {
    let triples = store
        .triples_with_subject(&S::term_as_subject(node)?)
        .map_err(ValidationError::new_graph_error::<S>)?;
    let values = triples.into_iter().map(|triple| {
        let (_, property, value) = triple.into_components();
        (property.into(), S::term_as_object(&value).ok())
    });
    Ok(values
        .filter(|(property, _)| !allowed.iter().any(|properties| properties.contains(property)))
        .collect())
}

/// Like [`disallowed`], with a query that leaves the allowed properties out.
#[cfg(feature = "sparql-constraints")]
fn query_disallowed<S: QueryRDF>(
    store: &S,
    node: &S::Term,
    allowed: &[&HashSet<IriS>],
) -> Result<Vec<PropertyValue>, ValidationError> {
    let properties: Vec<String> = allowed
        .iter()
        .copied()
        .flatten()
        .map(|iri| format!("<{iri}>"))
        .collect();
    let filter = if properties.is_empty() {
        String::new()
    } else {
        format!("FILTER (?p NOT IN ({}))", properties.join(", "))
    };
    let query = formatdoc! {"
        SELECT ?p ?o WHERE {{ {node} ?p ?o . {filter} }}
    "};
    let solutions = store
        .query_select(&query)
        .map_err(ValidationError::select_query_error::<S>)?;
    let mut found = Vec::new();
    for solution in solutions.iter() {
        let property = solution.find_solution("p").map(S::term_as_object).transpose()?;
        if let Some(Object::Iri(property)) = property {
            let value = solution
                .find_solution("o")
                .and_then(|value| S::term_as_object(value).ok());
            found.push((property, value));
        }
    }
    Ok(found)
}
