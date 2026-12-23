use crate::ast::ASTNodeExpr;
use crate::rdf::parsers::node_expr::functions::{functions_with_key, kind_of, parameters};
use crate::rdf::parsers::node_expr::{Neighs, expr_list, node_expr_from_term, optional_expr, single, to_object};
use crate::types::{ArgKey, Arguments, FunctionKind, SparqlFunction};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_int;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfVocabulary, ShaclNodeExprVocab, SparqlVocab};
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::collections::BTreeSet;

pub(crate) fn arg<RDF: FocusRDF>(
    neighs: &Neighs<RDF>,
    _: &mut RDF,
    _: &RDF::Term,
    _: usize,
    _: &mut usize,
) -> Result<Option<ASTNodeExpr>, RDFError> {
    single::<RDF>(neighs, &ShaclNodeExprVocab::shnex_arg())?
        .map(|term| {
            Ok(ASTNodeExpr::Arg(match to_object::<RDF>(&term)? {
                Object::Iri(path) => ArgKey::Parameter(path),
                _ => ArgKey::Index(term_to_int::<RDF>(&term)?),
            }))
        })
        .transpose()
}

/// Parses a call of a function of SPARQL, or of one that the shapes graph defines.
pub(crate) fn call<RDF: FocusRDF>(
    neighs: &Neighs<RDF>,
    rdf: &mut RDF,
    term: &RDF::Term,
    depth: usize,
    steps: &mut usize,
) -> Result<Option<ASTNodeExpr>, RDFError> {
    if let Some((property, argument)) = only_triple::<RDF>(neighs) {
        if property.as_str().starts_with(SparqlVocab::BASE) {
            let arguments = list_arguments(argument, rdf, depth, steps)?;
            return sparql_call(&property, arguments).map(Some);
        }
        if kind_of(rdf, &RDF::iris_as_term(&property))? == Some(FunctionKind::List) {
            return Ok(Some(ASTNodeExpr::Call {
                function: property,
                arguments: Arguments::List(list_arguments(argument, rdf, depth, steps)?),
            }));
        }
    }

    let mut functions = BTreeSet::new();
    for (property, _) in neighs.iter().filter(|(_, values)| values.len() == 1) {
        functions.extend(functions_with_key(rdf, &property.clone().into())?);
    }
    let Some(function) = functions.pop_first() else {
        return Ok(None);
    };
    if let Some(other) = functions.pop_first() {
        return Err(RDFError::DefaultError {
            msg: format!("{term} has a key parameter of {function} and one of {other}"),
        });
    }
    let mut arguments = Vec::new();
    for parameter in parameters(rdf, &function.clone().into())? {
        if let Some(argument) = optional_expr::<RDF>(neighs, &parameter.path, rdf, depth, steps)? {
            arguments.push((parameter.path, argument));
        }
    }
    Ok(Some(ASTNodeExpr::Call {
        function,
        arguments: Arguments::Named(arguments),
    }))
}

fn sparql_call(property: &IriS, arguments: Vec<ASTNodeExpr>) -> Result<ASTNodeExpr, RDFError> {
    let function = SparqlFunction::from_iri(property).ok_or_else(|| RDFError::DefaultError {
        msg: format!("{property} is not a function of SPARQL"),
    })?;
    if !function.takes(arguments.len()) {
        return Err(RDFError::DefaultError {
            msg: format!("{function} does not take {} arguments", arguments.len()),
        });
    }
    Ok(ASTNodeExpr::SparqlCall { function, arguments })
}

/// The predicate and object of the triple of a node expression that has only one.
fn only_triple<RDF: FocusRDF>(neighs: &Neighs<RDF>) -> Option<(IriS, &RDF::Term)> {
    let mut triples = neighs
        .iter()
        .flat_map(|(property, values)| values.iter().map(move |value| (property, value)));
    let (property, value) = triples.next().filter(|_| triples.next().is_none())?;
    Some((property.clone().into(), value))
}

/// Parses the arguments of a list parameter function: the members of a list, or a single argument.
fn list_arguments<RDF: FocusRDF>(
    term: &RDF::Term,
    rdf: &mut RDF,
    depth: usize,
    steps: &mut usize,
) -> Result<Vec<ASTNodeExpr>, RDFError> {
    let is_list = match to_object::<RDF>(term)? {
        Object::Iri(iri) => iri == RdfVocab::rdf_nil(),
        Object::BlankNode(_) => !rdf.objects_for(term, &RdfVocab::rdf_first().into())?.is_empty(),
        _ => false,
    };
    if is_list {
        expr_list(term, rdf, depth, steps)
    } else {
        Ok(vec![node_expr_from_term(term, rdf, depth, steps)?])
    }
}
