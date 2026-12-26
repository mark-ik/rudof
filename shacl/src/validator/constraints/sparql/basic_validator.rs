use crate::error::ValidationError;
use crate::ir::components::BasicSparql;
use crate::ir::{IRComponent, IRSchema, IRShape};
#[cfg(feature = "sparql-constraints")]
use crate::rdf::terms::to_oxrdf;
#[cfg(feature = "sparql-constraints")]
use crate::sparql::PreboundQuery;
#[cfg(feature = "sparql-constraints")]
use crate::types::{Functions, MessageMap, object_to_message_value};
#[cfg(feature = "sparql-constraints")]
use crate::validator::ShaclEdition;
#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::BasicSparqlValidator;
use crate::validator::constraints::NativeValidator;
use crate::validator::engine::Engine;
#[cfg(feature = "sparql-constraints")]
use crate::validator::nodes::FocusNodes;
use crate::validator::nodes::ValueNodes;
#[cfg(feature = "sparql-constraints")]
use crate::validator::report::Evidence;
use crate::validator::report::ValidationOutcome;
#[cfg(feature = "sparql-constraints")]
use crate::validator::report::ValidationResult;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::{QueryRDF, QuerySolution, QuerySolutions};
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::Object;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::Debug;
#[cfg(feature = "sparql-constraints")]
use std::sync::Arc;

impl<RDF: NeighsRDF + Debug + 'static> NativeValidator<RDF> for BasicSparql {
    fn validate_native(
        &self,
        _: &IRComponent,
        _: &IRShape,
        _: &RDF,
        _: &mut dyn Engine<RDF>,
        _: &ValueNodes<RDF>,
        _: Option<&IRShape>,
        _: Option<&SHACLPath>,
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        // Silently skip since sh:sparql requires a SPARQL engine
        Ok(ValidationOutcome::new())
    }
}

#[cfg(feature = "sparql-constraints")]
impl BasicSparql {
    /// The solutions for `focus_node` that are violations: all those of a SELECT query, and one for
    /// each value node that an ASK query answers with false.
    fn solutions<RDF: QueryRDF + NeighsRDF + Debug>(
        &self,
        query: &PreboundQuery,
        shape: &IRShape,
        store: &RDF,
        engine: &mut dyn Engine<RDF>,
        focus_node: &RDF::Term,
        value_nodes: &FocusNodes<RDF>,
        shapes_graph: &IRSchema,
    ) -> Result<QuerySolutions<RDF>, ValidationError> {
        let mut bindings = vec![("this", to_oxrdf::<RDF>(focus_node)?)];
        // SHACL 1.2 has only the variables above and below
        let optional = engine.edition_rules().edition == ShaclEdition::V1_0;
        if optional && query.mentions("shapesGraph") {
            let name = store.query_shapes_graph().ok_or_else(|| {
                ValidationError::QueryError("this store does not expose a shapes graph to SPARQL".into())
            })?;
            bindings.push(("shapesGraph", name.into()));
        }
        if optional && query.mentions("currentShape") {
            bindings.push(("currentShape", shape.id().clone().into()));
        }
        if let Some(invocation) = self.invocation() {
            let parameters = invocation.parameters.iter();
            bindings.extend(parameters.filter_map(|(name, (_, value))| Some((name.as_str(), value.clone()?.into()))));
        }
        if !query.is_ask() {
            return Ok(query.select(&bindings, store, engine, shapes_graph)?);
        }
        let mut failed = Vec::new();
        for value in value_nodes.iter() {
            engine.check_stop()?;
            bindings.push(("value", to_oxrdf::<RDF>(value)?));
            if !query.ask(&bindings, store, engine, shapes_graph)? {
                failed.push(QuerySolution::new(
                    vec!["this".to_owned().into(), "value".to_owned().into()],
                    vec![Some(focus_node.clone()), Some(value.clone())],
                ));
            }
            bindings.pop();
        }
        Ok(QuerySolutions::new(failed, prefixmap::PrefixMap::new()))
    }
}

#[cfg(feature = "sparql-constraints")]
impl<RDF: QueryRDF + NeighsRDF + Debug + 'static> BasicSparqlValidator<RDF> for BasicSparql {
    fn validate_sparql(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &RDF,
        engine: &mut dyn Engine<RDF>,
        value_nodes: &ValueNodes<RDF>,
        _: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        if self.deactivated() == Some(true) {
            return Ok(ValidationOutcome::new());
        }

        let invocation = self.invocation();
        let query = match self.query() {
            Some(query) => Arc::clone(query),
            None => Arc::new(self.parse_query(maybe_path, &Functions::new())?),
        };
        query.check_edition(engine.edition_rules().edition)?;
        let constraint_component = Object::Iri(
            invocation
                .map(|i| i.component.clone())
                .unwrap_or_else(|| component.into()),
        );
        let mut outcome = ValidationOutcome::new();

        for (focus_node, values) in value_nodes.iter() {
            // The steps of its function calls count for this focus node only
            let outer_steps = std::mem::take(&mut engine.node_expr_state().steps);
            let solutions = self.solutions(&query, shape, store, engine, focus_node, values, shapes_graph);
            engine.node_expr_state().steps = outer_steps;
            let solutions = solutions?;

            let mut any_violation = false;
            for sol in solutions.iter() {
                value_nodes.check_limits(shape, &outcome)?;
                // A binding of ?failure = true signals a constraint failure
                if let Some(failure_term) = sol.find_solution("failure")
                    && let Ok(Object::Literal(ConcreteLiteral::BooleanLiteral(true))) =
                        RDF::term_as_object(failure_term)
                {
                    return Err(ValidationError::QueryError(
                        "SPARQL constraint produced a failure".to_owned(),
                    ));
                }

                // Each non-failure solution is a violation
                let result_focus = if let Some(this_term) = sol.find_solution("this") {
                    RDF::term_as_object(this_term)?
                } else {
                    RDF::term_as_object(focus_node)?
                };

                // sh:resultPath: prefer ?path binding, then fall back to the shape's path
                let result_path = sol
                    .find_solution("path")
                    .and_then(|t| {
                        if let Ok(Object::Iri(iri)) = RDF::term_as_object(t) {
                            Some(SHACLPath::Predicate { pred: iri })
                        } else {
                            None
                        }
                    })
                    .or_else(|| maybe_path.cloned());

                // sh:value: use ?value binding, or fall back to the focus node
                let value = sol
                    .find_solution("value")
                    .and_then(|t| RDF::term_as_object(t).ok())
                    .or_else(|| {
                        maybe_path
                            .is_none()
                            .then(|| RDF::term_as_object(focus_node).ok())
                            .flatten()
                    });

                // sh:resultMessage: prefer ?message binding, then self.message.
                // In self.message, replace the {?varName} and {$varName} blocks with the SELECT result values.
                // If the query does not select $this, use the focus node as the value of $this.
                let message = if let Some(msg_term) = sol.find_solution("message")
                    && let Object::Literal(literal) = RDF::term_as_object(msg_term)?
                {
                    MessageMap::from(vec![literal])
                } else {
                    let resolve = |name: &str| {
                        let term = sol
                            .find_solution(name)
                            .or_else(|| (name == "this").then_some(focus_node));
                        term.and_then(|t| RDF::term_as_object(t).ok())
                            .or_else(|| invocation?.parameters.get(name)?.1.clone())
                            .map(|obj| object_to_message_value(&obj))
                    };
                    self.message().map(|m| m.interpolate(resolve)).unwrap_or_default()
                };

                any_violation = true;
                outcome.push_violation(
                    ValidationResult::new(result_focus, constraint_component.clone(), shape.severity().clone())
                        .with_source(Some(shape.id().clone()))
                        .with_source_constraint(self.source().cloned())
                        .with_path(result_path)
                        .with_value(value)
                        .with_message(message),
                );
            }

            if !any_violation {
                let focus_obj = RDF::term_as_object(focus_node)?;
                outcome.push_evidence(
                    Evidence::new(focus_obj, constraint_component.clone())
                        .with_source(Some(shape.id().clone()))
                        .with_path(maybe_path.cloned()),
                );
            }
        }

        Ok(outcome)
    }
}
