use crate::types::Value;
use prefixmap::IriRef;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{
    ApplyRdfParser, ListParser, MIN_PARSE_STEPS, PARSE_STEPS_PER_TRIPLE, ParseBudget, TermParser,
};
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::{term_to_bool, term_to_int, term_to_literal};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use rudof_rdf::rdf_core::term::{Object, Term};
use rudof_rdf::rdf_core::vocabs::XsdVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError, Rdf};
use std::fmt::Display;
use std::sync::Arc;

pub(crate) fn terms_as_nodes<RDF: Rdf>(terms: Vec<RDF::Term>) -> Result<Vec<Object>, RDFError> {
    terms
        .into_iter()
        .map(|t| {
            let term_name = t.to_string();
            RDF::term_as_object(&t).map_err(|_| RDFError::FailedTermToRDFNodeError { term: term_name })
        })
        .collect()
}

pub(crate) fn term_to_value<RDF: Rdf>(term: &RDF::Term) -> Result<Value, RDFError> {
    Ok(match RDF::term_as_object(term)? {
        Object::Iri(iri) => Value::Iri(IriRef::Iri(iri)),
        Object::Literal(literal) => Value::Literal(literal),
        other => Value::Other(other),
    })
}

pub(crate) fn term_to_concrete_literal<RDF: FocusRDF>(term: &RDF::Term) -> Result<ConcreteLiteral, RDFError> {
    let literal = term_to_literal::<RDF>(term)?;
    literal.clone().try_into().map_err(|_| RDFError::LiteralAsSLiteral {
        literal: literal.to_string(),
    })
}

/// Whether `term` is `true`, by which SHACL means that RDF term: `"1"^^xsd:boolean` activates no constraint.
pub(crate) fn term_is_true<RDF: FocusRDF>(term: &RDF::Term) -> Result<bool, RDFError> {
    term_to_bool::<RDF>(term).or_else(|error| match RDF::term_as_object(term)? {
        Object::Literal(ConcreteLiteral::DatatypeLiteral { datatype, .. })
            if datatype.get_iri().ok() == Some(XsdVocab::xsd_boolean_ref()) =>
        {
            Ok(false)
        },
        _ => Err(error),
    })
}

/// Reads how many nodes there can be.
pub(crate) fn term_to_count<RDF: FocusRDF>(term: &RDF::Term) -> Result<usize, RDFError> {
    let count = term_to_int::<RDF>(term)?;
    usize::try_from(count).map_err(|_| RDFError::DefaultError {
        msg: format!("{count} is less than zero"),
    })
}

/// Parses the focus node with `read`.
pub(crate) fn term_as<RDF: FocusRDF, T>(
    read: fn(&RDF::Term) -> Result<T, RDFError>,
) -> impl RDFNodeParse<RDF, Output = T> {
    TermParser::new().flat_map(move |term| read(&term))
}

/// Takes `n` of the `steps` left, for what parsing `term` has built. If fewer are left it takes them all,
/// so that [`ParseBudget::spend`] counts the graph and runs the parse again.
pub(crate) fn take_steps(term: &impl Display, steps: &mut usize, n: usize) -> Result<(), RDFError> {
    let Some(left) = steps.checked_sub(n) else {
        *steps = 0;
        return Err(RDFError::DefaultError {
            msg: format!(
                "Parsing {term} takes more than {MIN_PARSE_STEPS} steps plus {PARSE_STEPS_PER_TRIPLE} per triple of the graph"
            ),
        });
    };
    *steps = left;
    Ok(())
}

/// Parses the values that the focus node stands for: itself if it is an IRI, or the IRIs of the SHACL
/// list that it is.
pub(crate) fn iri_or_list<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<IriS>> {
    ApplyRdfParser::new(move |rdf: &mut RDF| {
        let focus = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let terms = if focus.is_iri() {
            vec![focus]
        } else {
            list_with_budget(budget.clone()).parse_focused(rdf)?
        };
        iris_of::<RDF>(&terms)
    })
}

/// The IRIs that `terms` have to be.
pub(crate) fn iris_of<RDF: Rdf>(terms: &[RDF::Term]) -> Result<Vec<IriS>, RDFError> {
    let iris = terms.iter().map(|term| match RDF::term_as_object(term)? {
        Object::Iri(iri) => Ok(iri),
        _ => Err(RDFError::ExpectedIRIError { term: term.to_string() }),
    });
    iris.collect()
}

/// Parses the RDF list at the focus node, taking a step from `budget` for each member once the free
/// ones run out, so a list shared by many shapes cannot multiply the work.
pub(crate) fn list_with_budget<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<RDF::Term>> {
    ApplyRdfParser::new(move |rdf: &mut RDF| {
        let head = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let members = ListParser::new().parse_focused(rdf)?;
        let charged = budget.take_free_members(members.len());
        budget.spend(rdf, |_, steps| take_steps(&head, steps, charged))?;
        Ok(members)
    })
}
