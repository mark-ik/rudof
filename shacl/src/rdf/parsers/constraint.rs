//! A constraint can declare its own `sh:severity`, `sh:message` and `sh:deactivated` on the reifiers of
//! the triples that hold its parameters: <https://www.w3.org/TR/shacl12-core/#severity>

use crate::ast::{ASTComponent, ASTNodeExpr};
use crate::rdf::parsers::node_expr::single_node_expr;
use crate::rdf::parsers::non_shape::message;
use crate::types::{Overrides, Severity};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::fmt::Display;
use std::sync::Arc;

pub(crate) type Constraint = (ASTComponent, Option<Overrides<ASTNodeExpr>>);

/// Parses the constraints that the values of `parameter` declare, one for each value, with a parser
/// that has the value as its focus.
pub(crate) fn constraint_per_value<P>(parameter: IriS, budget: Arc<ParseBudget>, parser: P) -> ConstraintPerValue<P> {
    ConstraintPerValue {
        parameter,
        budget,
        parser,
        at_most_one: false,
    }
}

/// Like [`constraint_per_value`], for a parameter that a shape can have only one value for.
pub(crate) fn constraint_of_one_value<P>(
    parameter: IriS,
    budget: Arc<ParseBudget>,
    parser: P,
) -> ConstraintPerValue<P> {
    ConstraintPerValue {
        at_most_one: true,
        ..constraint_per_value(parameter, budget, parser)
    }
}

pub(crate) struct ConstraintPerValue<P> {
    parameter: IriS,
    budget: Arc<ParseBudget>,
    parser: P,
    at_most_one: bool,
}

impl<RDF: FocusRDF, P: RDFNodeParse<RDF, Output = ASTComponent>> RDFNodeParse<RDF> for ConstraintPerValue<P> {
    type Output = Vec<Constraint>;

    fn parse_focused(&self, rdf: &mut RDF) -> Result<Self::Output, RDFError> {
        let shape = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let values = rdf.objects_for(&shape, &self.parameter.clone().into())?;
        if self.at_most_one && values.len() > 1 {
            return Err(more_than_one_value(&shape, &self.parameter));
        }
        let mut constraints = Vec::new();
        for value in values {
            rdf.set_focus(&value);
            let component = self
                .parser
                .parse_focused(rdf)
                .map_err(|error| malformed_value(&shape, &self.parameter, &value, &error))?;
            let overrides = overrides_of(rdf, &shape, [(self.parameter.clone(), value)], &self.budget)?;
            constraints.push((component, overrides));
        }
        rdf.set_focus(&shape);
        Ok(constraints)
    }
}

/// The value of a parameter that a shape can have only one value for.
pub(crate) fn one_value<RDF: FocusRDF>(rdf: &RDF, parameter: &IriS) -> Result<Option<RDF::Term>, RDFError> {
    let shape = rdf.get_focus().ok_or(RDFError::NoFocusNodeError)?;
    let mut values = rdf.objects_for(shape, &parameter.clone().into())?.into_iter();
    let value = values.next();
    if values.next().is_some() {
        return Err(more_than_one_value(shape, parameter));
    }
    Ok(value)
}

/// Like [`one_value`], as `read` reads the value.
pub(crate) fn one_value_as<RDF: FocusRDF, T>(
    rdf: &RDF,
    parameter: &IriS,
    read: fn(&RDF::Term) -> Result<T, RDFError>,
) -> Result<Option<T>, RDFError> {
    let shape = rdf.get_focus().ok_or(RDFError::NoFocusNodeError)?;
    one_value(rdf, parameter)?
        .map(|value| read(&value).map_err(|error| malformed_value(shape, parameter, &value, &error)))
        .transpose()
}

fn malformed_value(shape: &impl Display, parameter: &IriS, value: &impl Display, error: &RDFError) -> RDFError {
    RDFError::DefaultError {
        msg: format!("{shape} cannot have {value} for {parameter}: {error}"),
    }
}

fn more_than_one_value(shape: &impl Display, parameter: &IriS) -> RDFError {
    RDFError::DefaultError {
        msg: format!("{shape} has more than one value for {parameter}"),
    }
}

/// Parses the one constraint that `parameters` declare together, with a parser that has the shape as
/// its focus.
pub(crate) fn constraint<P>(
    parameters: impl IntoIterator<Item = IriS>,
    budget: &Arc<ParseBudget>,
    parser: P,
) -> SingleConstraint<P> {
    SingleConstraint {
        parameters: parameters.into_iter().collect(),
        budget: budget.clone(),
        parser,
    }
}

pub(crate) struct SingleConstraint<P> {
    parameters: Vec<IriS>,
    budget: Arc<ParseBudget>,
    parser: P,
}

impl<RDF: FocusRDF, P: RDFNodeParse<RDF, Output = Vec<ASTComponent>>> RDFNodeParse<RDF> for SingleConstraint<P> {
    type Output = Vec<Constraint>;

    fn parse_focused(&self, rdf: &mut RDF) -> Result<Self::Output, RDFError> {
        let shape = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let components = self.parser.parse_focused(rdf)?;
        rdf.set_focus(&shape);
        if components.is_empty() {
            return Ok(Vec::new());
        }
        let mut triples = Vec::new();
        for parameter in &self.parameters {
            let values = rdf.objects_for(&shape, &parameter.clone().into())?;
            triples.extend(values.into_iter().map(|value| (parameter.clone(), value)));
        }
        let overrides = overrides_of(rdf, &shape, triples, &self.budget)?;
        Ok(components.into_iter().map(|c| (c, overrides.clone())).collect())
    }
}

/// Adds the overrides of the triple `shape parameter source` to each `(source, item)` that `parser` gives.
pub(crate) fn with_overrides<P>(parameter: IriS, budget: Arc<ParseBudget>, parser: P) -> WithOverrides<P> {
    WithOverrides {
        parameter,
        budget,
        parser,
    }
}

pub(crate) struct WithOverrides<P> {
    parameter: IriS,
    budget: Arc<ParseBudget>,
    parser: P,
}

impl<RDF: FocusRDF, T, P: RDFNodeParse<RDF, Output = Vec<(Object, T)>>> RDFNodeParse<RDF> for WithOverrides<P> {
    type Output = Vec<(T, Option<Overrides<ASTNodeExpr>>)>;

    fn parse_focused(&self, rdf: &mut RDF) -> Result<Self::Output, RDFError> {
        let shape = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let mut items = Vec::new();
        for (source, item) in self.parser.parse_focused(rdf)? {
            let overrides = overrides_of(rdf, &shape, [(self.parameter.clone(), source.into())], &self.budget)?;
            items.push((item, overrides));
        }
        rdf.set_focus(&shape);
        Ok(items)
    }
}

/// What the reifiers of the triples of a constraint declare for it: each of `triples` is a parameter of
/// `shape` and its value. The focus is `shape` afterwards.
pub(crate) fn overrides_of<RDF: FocusRDF>(
    rdf: &mut RDF,
    shape: &RDF::Term,
    triples: impl IntoIterator<Item = (IriS, RDF::Term)>,
    budget: &Arc<ParseBudget>,
) -> Result<Option<Overrides<ASTNodeExpr>>, RDFError> {
    let subject = RDF::term_as_subject(shape)?;
    let mut overrides = Overrides::default();
    for (parameter, value) in triples {
        let triple = RDF::Triple::new(subject.clone(), parameter, value);
        let reifiers: Vec<_> = rdf
            .reifiers_of_triple(&triple)
            .map_err(|e| RDFError::DefaultError {
                msg: format!("Looking up the reifiers of {triple}: {e}"),
            })?
            .collect();
        for reifier in reifiers {
            add_declarations(rdf, &RDF::subject_as_term(&reifier), budget, &mut overrides)?;
        }
    }
    rdf.set_focus(shape);
    Ok((overrides != Overrides::default()).then_some(overrides))
}

/// Adds the `sh:severity`, `sh:message` and `sh:deactivated` of `node` to `overrides`.
pub(crate) fn add_declarations<RDF: FocusRDF>(
    rdf: &mut RDF,
    node: &RDF::Term,
    budget: &Arc<ParseBudget>,
    overrides: &mut Overrides<ASTNodeExpr>,
) -> Result<(), RDFError> {
    for value in rdf.objects_for(node, &ShaclVocab::sh_severity().into())? {
        let severity = match RDF::term_as_object(&value)? {
            Object::Iri(iri) => Severity::from(&iri),
            _ => {
                return Err(RDFError::ExpectedIRIError {
                    term: value.to_string(),
                });
            },
        };
        if overrides.severity.get_or_insert_with(|| severity.clone()) != &severity {
            return Err(RDFError::DefaultError {
                msg: format!("A constraint has at most one sh:severity, {node} has another"),
            });
        }
    }
    rdf.set_focus(node);
    if let Some(messages) = message().parse_focused(rdf)? {
        overrides.message = Some(messages.merge(overrides.message.take().unwrap_or_default(), false));
    }
    rdf.set_focus(node);
    let deactivated = single_node_expr(ShaclVocab::sh_deactivated(), budget.clone()).parse_focused(rdf)?;
    overrides.deactivated.extend(deactivated);
    Ok(())
}
