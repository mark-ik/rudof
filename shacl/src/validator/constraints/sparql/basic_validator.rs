use crate::error::ValidationError;
use crate::ir::components::BasicSparql;
use crate::ir::{IRComponent, IRSchema, IRShape};
#[cfg(feature = "sparql-constraints")]
use crate::types::{MessageMap, object_to_message_value};
#[cfg(feature = "sparql-constraints")]
use crate::validator::ShaclEdition;
#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::BasicSparqlValidator;
use crate::validator::constraints::NativeValidator;
#[cfg(feature = "sparql-constraints")]
use crate::validator::constraints::sparql::prebind::PreboundQuery;
use crate::validator::engine::Engine;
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
    /// Checks what every edition refuses: the one that validation follows is not known yet, and
    /// SHACL 1.0 refuses all that 1.2 does.
    pub(crate) fn check_syntax(&self, path: Option<&SHACLPath>) -> Result<(), ValidationError> {
        self.query_for(path, false, ShaclEdition::V1_2).map(drop)
    }

    pub(crate) fn check_declaration(&self, is_property: bool) -> Result<(), ValidationError> {
        self.query_for(None, is_property, ShaclEdition::V1_2).map(drop)
    }

    fn query_for(
        &self,
        maybe_path: Option<&SHACLPath>,
        property_declaration: bool,
        edition: ShaclEdition,
    ) -> Result<PreboundQuery, ValidationError> {
        let prefix_header = self
            .prefixes()
            .map(|p| {
                p.iter()
                    .map(|(prefix, iri)| format!("PREFIX {prefix}: <{iri}>\n"))
                    .collect::<String>()
            })
            .unwrap_or_default();

        let invocation = self.invocation();
        let parameters: Vec<_> = invocation
            .into_iter()
            .flat_map(|i| i.parameters.keys().map(String::as_str))
            .collect();
        let query = PreboundQuery::parse(
            &format!("{prefix_header}{}", self.select()),
            &parameters,
            maybe_path,
            property_declaration,
            edition,
        )?;
        if query.is_ask() != invocation.is_some_and(|i| i.ask) {
            return Err(ValidationError::QueryError(
                "SPARQL query form differs from the validator declaration".into(),
            ));
        }
        Ok(query)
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
        _: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError> {
        if self.deactivated() == Some(true) {
            return Ok(ValidationOutcome::new());
        }

        let invocation = self.invocation();
        let query = self.query_for(maybe_path, false, engine.edition_rules().edition)?;
        let constraint_component = Object::Iri(
            invocation
                .map(|i| i.component.clone())
                .unwrap_or_else(|| component.into()),
        );
        let mut outcome = ValidationOutcome::new();

        for (focus_node, values) in value_nodes.iter() {
            let mut bindings = vec![("this", RDF::term_as_object(focus_node)?.into())];
            if query.shapes_graph {
                let name = store.query_shapes_graph().ok_or_else(|| {
                    ValidationError::QueryError("this store does not expose a shapes graph to SPARQL".into())
                })?;
                bindings.push(("shapesGraph", name.into()));
            }
            if query.current_shape {
                bindings.push(("currentShape", shape.id().clone().into()));
            }
            if let Some(invocation) = invocation {
                bindings.extend(
                    invocation
                        .parameters
                        .iter()
                        .filter_map(|(name, (_, value))| Some((name.as_str(), value.clone()?.into()))),
                );
            }
            let term_function = store.query_term_function();
            let solutions = if query.is_ask() {
                let mut failed = Vec::new();
                for value in values.iter() {
                    bindings.push(("value", RDF::term_as_object(value)?.into()));
                    let bound = query.bind_algebra(&bindings, term_function.as_ref())?;
                    if !store
                        .query_ask_algebra(&bound)
                        .map_err(|e| ValidationError::QueryError(e.to_string()))?
                    {
                        failed.push(QuerySolution::new(
                            vec!["this".to_owned().into(), "value".to_owned().into()],
                            vec![Some(focus_node.clone()), Some(value.clone())],
                        ));
                    }
                    bindings.pop();
                }
                QuerySolutions::new(failed, prefixmap::PrefixMap::new())
            } else {
                let bound = query.bind_algebra(&bindings, term_function.as_ref())?;
                store
                    .query_select_algebra(&bound)
                    .map_err(ValidationError::select_query_error::<RDF>)?
            };

            let mut any_violation = false;
            for sol in solutions.iter() {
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
