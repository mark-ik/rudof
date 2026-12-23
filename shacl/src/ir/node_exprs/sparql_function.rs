//! The values of the functions and operators of SPARQL, which its evaluator computes without a graph.

use crate::error::IRError;
use crate::rdf::terms::{from_oxrdf, to_oxrdf};
use crate::types::SparqlFunction;
use oxrdf::vocab::xsd;
use oxrdf::{Literal, Term, Variable};
use rudof_rdf::rdf_core::Rdf;
use spareval::QueryEvaluator;
use sparopt::algebra::{Expression, Function};

/// The value of `function` for the nodes `arguments`, `None` if it is an error.
pub(super) fn apply<RDF: Rdf>(function: SparqlFunction, arguments: &[RDF::Term]) -> Result<Option<RDF::Term>, IRError> {
    let arguments = arguments.iter().map(to_oxrdf::<RDF>);
    let arguments: Vec<_> = arguments.collect::<Result<_, _>>()?;
    let value = match arguments.as_slice() {
        [a, b] if function.name() == "sameValue" => same_value(a, b).map(|same| Literal::from(same).into()),
        arguments => evaluate(arguments, |arguments| expression(function.name(), arguments)),
    };
    Ok(value.map(from_oxrdf::<RDF>).transpose()?)
}

/// The effective boolean value of `node`, `None` if it is an error.
pub(super) fn truth<RDF: Rdf>(node: &RDF::Term) -> Result<Option<bool>, IRError> {
    let node = to_oxrdf::<RDF>(node)?;
    let variable = variable(0);
    let expression = Expression::Variable(variable.clone());
    Ok(QueryEvaluator::new().evaluate_effective_boolean_value_expression(&expression, [(&variable, node)]))
}

fn variable(index: usize) -> Variable {
    Variable::new_unchecked(format!("a{index}"))
}

/// The value of the expression that `build` makes of `arguments`. They are the values of variables,
/// as an expression cannot have a blank node or a triple term as a constant.
fn evaluate(arguments: &[Term], build: impl FnOnce(Vec<Expression>) -> Option<Expression>) -> Option<Term> {
    let variables: Vec<_> = (0..arguments.len()).map(variable).collect();
    let expression = build(variables.iter().cloned().map(Expression::Variable).collect())?;
    QueryEvaluator::new().evaluate_expression(&expression, variables.iter().zip(arguments.iter().cloned()))
}

/// `sameValue`, which SPARQL queries cannot call. It is `=` for terms, but NaN is the value of NaN.
///
/// See <https://www.w3.org/TR/sparql12-query/#func-sameValue>.
fn same_value(a: &Term, b: &Term) -> Option<bool> {
    let is_nan =
        |literal: &Literal| [xsd::DOUBLE, xsd::FLOAT].contains(&literal.datatype()) && literal.value() == "NaN";
    match (a, b) {
        _ if a == b => Some(true),
        // Only the values of the objects can be an error
        (Term::Triple(a), Term::Triple(b)) => {
            let same = same_value(&a.object, &b.object)?;
            Some(same && a.subject == b.subject && a.predicate == b.predicate)
        },
        (Term::Literal(a), Term::Literal(b)) if is_nan(a) && is_nan(b) => Some(true),
        _ => {
            let equal = evaluate(&[a.clone(), b.clone()], |terms| expression("equals", terms))?;
            Some(equal == Literal::from(true).into())
        },
    }
}

/// The expression that applies the function or operator `name` to `arguments`.
fn expression(name: &str, arguments: Vec<Expression>) -> Option<Expression> {
    let function = match name {
        "abs" => Function::Abs,
        "bnode" => Function::BNode,
        "ceil" => Function::Ceil,
        "concat" => Function::Concat,
        "contains" => Function::Contains,
        "datatype" => Function::Datatype,
        "day" => Function::Day,
        "encode-for-uri" => Function::EncodeForUri,
        "floor" => Function::Floor,
        "hasLang" => Function::HasLang,
        "hasLangdir" => Function::HasLangDir,
        "hours" => Function::Hours,
        "iri" | "uri" => Function::Iri,
        "isBlank" => Function::IsBlank,
        "isIRI" | "isURI" => Function::IsIri,
        "isLiteral" => Function::IsLiteral,
        "isNumeric" => Function::IsNumeric,
        "isTriple" => Function::IsTriple,
        "lang" => Function::Lang,
        "langMatches" => Function::LangMatches,
        "langdir" => Function::LangDir,
        "lcase" => Function::LCase,
        "md5" => Function::Md5,
        "minutes" => Function::Minutes,
        "month" => Function::Month,
        "now" => Function::Now,
        "object" => Function::Object,
        "predicate" => Function::Predicate,
        "rand" => Function::Rand,
        "regex" => Function::Regex,
        "replace" => Function::Replace,
        "round" => Function::Round,
        "seconds" => Function::Seconds,
        "sha1" => Function::Sha1,
        "sha256" => Function::Sha256,
        "sha384" => Function::Sha384,
        "sha512" => Function::Sha512,
        "str" => Function::Str,
        "strafter" => Function::StrAfter,
        "strbefore" => Function::StrBefore,
        "strdt" => Function::StrDt,
        "strends" => Function::StrEnds,
        "strlang" => Function::StrLang,
        "strlangdir" => Function::StrLangDir,
        "strlen" => Function::StrLen,
        "strstarts" => Function::StrStarts,
        "struuid" => Function::StrUuid,
        "subject" => Function::Subject,
        "substr" => Function::SubStr,
        "timezone" => Function::Timezone,
        "triple" => Function::Triple,
        "tz" => Function::Tz,
        "ucase" => Function::UCase,
        "uuid" => Function::Uuid,
        "year" => Function::Year,
        _ => return operator(name, arguments),
    };
    Some(Expression::FunctionCall(function, arguments))
}

fn operator(name: &str, arguments: Vec<Expression>) -> Option<Expression> {
    use Expression as E;
    let mut operands = arguments.into_iter().map(Box::new);
    let left = operands.next()?;
    Some(match (name, operands.next()) {
        ("logical-not", None) => E::Not(left),
        ("unary-minus", None) => E::UnaryMinus(left),
        ("unary-plus", None) => E::UnaryPlus(left),
        ("plus", Some(right)) => E::Add(left, right),
        ("subtract", Some(right)) => E::Subtract(left, right),
        ("multiply", Some(right)) => E::Multiply(left, right),
        ("divide", Some(right)) => E::Divide(left, right),
        ("equals", Some(right)) => E::Equal(left, right),
        ("not-equals", Some(right)) => E::Not(Box::new(E::Equal(left, right))),
        ("sameTerm", Some(right)) => E::SameTerm(left, right),
        ("less-than", Some(right)) => E::Less(left, right),
        ("less-than-or-equal", Some(right)) => E::LessOrEqual(left, right),
        ("greater-than", Some(right)) => E::Greater(left, right),
        ("greater-than-or-equal", Some(right)) => E::GreaterOrEqual(left, right),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_of_a_value_has_an_expression() {
        for function in SparqlFunction::all() {
            let without = ["bound", "coalesce", "if", "logical-and", "logical-or", "sameValue"];
            if without.contains(&function.name()) {
                continue;
            }
            for count in (0..=5).filter(|count| function.takes(*count)) {
                let arguments = vec![Expression::Variable(variable(0)); count];
                assert!(
                    expression(function.name(), arguments).is_some(),
                    "{function} of {count}"
                );
            }
        }
    }

    #[test]
    fn same_value_compares_values() {
        let term = |term: &str| term.parse::<Term>().unwrap();
        let typed =
            |value: &str, datatype: &str| term(&format!("\"{value}\"^^<http://www.w3.org/2001/XMLSchema#{datatype}>"));
        let triple = |object: &Term| term(&format!("<<( <urn:s> <urn:p> {object} )>>"));
        let (nan, float_nan) = (typed("NaN", "double"), typed("NaN", "float"));
        for (a, b, same) in [
            (typed("1", "integer"), typed("1.0", "decimal"), Some(true)),
            (typed("1", "integer"), typed("2", "integer"), Some(false)),
            (nan.clone(), nan.clone(), Some(true)),
            (nan.clone(), float_nan.clone(), Some(true)),
            (nan.clone(), typed("1", "double"), Some(false)),
            (term("<urn:a>"), term("<urn:a>"), Some(true)),
            (term("<urn:a>"), typed("1", "integer"), Some(false)),
            (term("_:a"), term("_:b"), Some(false)),
            (triple(&nan), triple(&float_nan), Some(true)),
            (triple(&nan), typed("1", "integer"), Some(false)),
            // The values of an ill-typed literal, and of one with an unknown datatype, are not known
            (typed("a", "integer"), typed("a", "integer"), Some(true)),
            (typed("a", "integer"), typed("1", "integer"), None),
            (term("\"a\"^^<urn:d>"), term("\"b\"^^<urn:d>"), None),
            (triple(&typed("a", "integer")), triple(&typed("1", "integer")), None),
        ] {
            assert_eq!(same_value(&a, &b), same, "{a} {b}");
            assert_eq!(same_value(&b, &a), same, "{b} {a}");
        }
    }
}
