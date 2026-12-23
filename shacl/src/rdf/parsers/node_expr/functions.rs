//! The functions that a shapes graph defines for its node expressions.
//!
//! See <https://www.w3.org/TR/shacl12-node-expr/#custom-node-expressions>.

use crate::ast::ASTNodeExpr;
use crate::rdf::error::ShaclParserError;
use crate::rdf::instances::{is_instance, is_subclass};
use crate::rdf::parsers::constraint::{one_value, one_value_as};
use crate::rdf::parsers::node_expr::{node_expr_from_term, to_object};
use crate::rdf::parsers::utils::term_is_true;
use crate::types::{Function, FunctionKind, FunctionParameter, Functions};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_iri;
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::{RdfVocabulary, ShaclNodeExprVocab, ShaclVocab, SparqlVocab};
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Parses the functions of the shapes graph. One without a `sh:bodyExpression` only documents a
/// built-in function.
pub(crate) fn functions<RDF: FocusRDF>(
    rdf: &mut RDF,
    budget: &ParseBudget,
) -> Result<Functions<ASTNodeExpr>, ShaclParserError> {
    let nodes = rdf
        .triples_with_predicate(&ShaclVocab::sh_body_expression().into())
        .map_err(|e| ShaclParserError::TriplesLookupError(e.to_string()))?
        .map(|triple| RDF::subject_as_term(&triple.into_subject()))
        .collect::<HashSet<_>>();

    let mut functions = Functions::new();
    let mut called_with: HashMap<IriS, IriS> = HashMap::new();
    for node in nodes {
        let (Object::Iri(id), Some(kind)) = (to_object::<RDF>(&node)?, kind_of(rdf, &node)?) else {
            continue;
        };
        let parameters = parameters(rdf, &node)?;
        let properties: Vec<IriS> = match kind {
            FunctionKind::List => vec![id.clone()],
            FunctionKind::Named => {
                let keys = parameters.iter().filter(|parameter| parameter.key);
                keys.map(|parameter| parameter.path.clone()).collect()
            },
        };
        if properties.is_empty() {
            return Err(malformed(format!("The function {id} has no parameter with sh:keyParameter true")).into());
        }
        for property in properties {
            let other = called_with.insert(property.clone(), id.clone());
            if is_built_in(&property) || other.is_some_and(|other| other != id) {
                return Err(malformed(format!(
                    "{property} calls the function {id}, but it already identifies another one"
                ))
                .into());
            }
        }

        rdf.set_focus(&node);
        let body = one_value(rdf, &ShaclVocab::sh_body_expression())?
            .ok_or_else(|| malformed(format!("The function {id} has no sh:bodyExpression")))?;
        let body = budget.spend(rdf, |rdf, steps| node_expr_from_term(&body, rdf, 0, steps))?;
        functions.insert(id, Function { kind, parameters, body });
    }
    Ok(functions)
}

/// How the function `node` takes its arguments, or `None` if the shapes graph does not define it.
pub(crate) fn kind_of<RDF: FocusRDF>(rdf: &RDF, node: &RDF::Term) -> Result<Option<FunctionKind>, RDFError> {
    if rdf
        .objects_for(node, &ShaclVocab::sh_body_expression().into())?
        .is_empty()
    {
        return Ok(None);
    }
    for kind in [FunctionKind::List, FunctionKind::Named] {
        let [class, superclass] = kind.classes().map(RDF::Term::from);
        if is_instance(rdf, node, &[class])? && is_subclass(rdf, HashSet::from([node.clone()]), &[superclass])? {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

/// The parameters of `function`, sorted by path.
pub(crate) fn parameters<RDF: FocusRDF>(
    rdf: &mut RDF,
    function: &RDF::Term,
) -> Result<Vec<FunctionParameter>, RDFError> {
    let mut parameters = Vec::new();
    for node in rdf.objects_for(function, &ShaclVocab::sh_parameter().into())? {
        rdf.set_focus(&node);
        let path = one_value_as(rdf, &ShaclVocab::sh_path(), term_to_iri::<RDF>)?
            .ok_or_else(|| malformed(format!("The parameter {node} of {function} has no sh:path")))?;
        let flag = |property: IriS| Ok::<_, RDFError>(one_value_as(rdf, &property, term_is_true::<RDF>)? == Some(true));
        parameters.push(FunctionParameter {
            node: to_object::<RDF>(&node)?,
            path,
            key: flag(ShaclVocab::sh_key_parameter())?,
            optional: flag(ShaclVocab::sh_optional())?,
        });
    }
    parameters.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(parameters)
}

/// The named parameter functions with `property` as a key parameter.
pub(crate) fn functions_with_key<RDF: FocusRDF>(rdf: &RDF, property: &IriS) -> Result<BTreeSet<IriS>, RDFError> {
    let property = RDF::iris_as_term(property);
    let mut functions = BTreeSet::new();
    for parameter in rdf.subjects_for(&ShaclVocab::sh_path().into(), &property)? {
        let keys = rdf.objects_for(&parameter, &ShaclVocab::sh_key_parameter().into())?;
        if !keys.iter().any(|key| term_is_true::<RDF>(key).unwrap_or(false)) {
            continue;
        }
        for function in rdf.subjects_for(&ShaclVocab::sh_parameter().into(), &parameter)? {
            if let Object::Iri(id) = to_object::<RDF>(&function)?
                && kind_of(rdf, &function)? == Some(FunctionKind::Named)
            {
                functions.insert(id);
            }
        }
    }
    Ok(functions)
}

/// Whether `property` identifies a built-in expression. The terms listed here only complete one.
fn is_built_in(property: &IriS) -> bool {
    let term = property.as_str().strip_prefix(ShaclNodeExprVocab::BASE);
    term.is_some_and(|term| !["nodes", "focusNode", "then", "else", "desc"].contains(&term))
        || property.as_str().starts_with(SparqlVocab::BASE)
        || [ShaclVocab::sh_select(), ShaclVocab::sh_sparql_expr()].contains(property)
}

fn malformed(msg: String) -> RDFError {
    RDFError::DefaultError { msg }
}
