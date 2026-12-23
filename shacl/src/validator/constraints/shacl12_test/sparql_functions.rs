//! The functions and operators of SPARQL as node expressions.

use super::functions::{evaluate, rewritten};
use super::{PREFIXES, conforms, parse};
use crate::rdf::ShaclParser;
use crate::validator::ShaclConfig;

const DATA: &str = "
    @prefix sparql: <http://www.w3.org/ns/sparql#> .
    :c :blank _:b ; :flag \"1\"^^xsd:boolean ; :age 17 .
    :d :age 18 .
";
const FUNCTIONS: &str = "
    :factorial a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression ;
        sh:bodyExpression [ sparql:if (
            [ sparql:less-than ( [ shnex:arg 0 ] 2 ) ]
            1
            [ sparql:multiply ( [ shnex:arg 0 ] [ :factorial [ sparql:subtract ( [ shnex:arg 0 ] 1 ) ] ] ) ]
        ) ] .
    :up a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression ;
        sh:bodyExpression [ :up [ sparql:plus ( [ shnex:arg 0 ] 1 ) ] ] .
";
/// Expressions without an output node, and with a failure.
const UNBOUND: &str = "[ shnex:var \"unbound\" ]";
const FAILING: &str = "[ sparql:abs \"a\" ]";

#[test]
fn functions_have_the_values_of_sparql() {
    let graph = [DATA, FUNCTIONS].concat();
    for (expr, nodes) in [
        ("[ sparql:plus ( 1 2 ) ]".to_owned(), "3"),
        ("[ sparql:abs [ sparql:unary-minus ( 5 ) ] ]".to_owned(), "5"),
        ("[ sparql:concat () ]".to_owned(), "\"\""),
        ("[ :factorial ( 5 ) ]".to_owned(), "120"),
        // Terms keep the way they are written, and blank nodes their identity
        ("[ sparql:str \"01\"^^xsd:integer ]".to_owned(), "\"01\""),
        ("[ sparql:str [ shnex:pathValues :flag ] ]".to_owned(), "\"1\""),
        (
            "[ sparql:sameTerm ( [ shnex:pathValues :blank ] [ shnex:pathValues :blank ] ) ]".to_owned(),
            "true",
        ),
        // An argument without an output node
        (format!("[ sparql:ucase {UNBOUND} ]"), ""),
        (format!("[ sparql:plus ( 1 {UNBOUND} ) ]"), ""),
    ] {
        assert_eq!(evaluate(&expr, &graph, Some("c")).as_deref(), Ok(nodes), "{expr}");
    }
}

#[test]
fn some_functions_can_do_without_the_value_of_an_argument() {
    let graph = [DATA, FUNCTIONS].concat();
    for (expr, nodes) in [
        (format!("[ sparql:bound {UNBOUND} ]"), "false"),
        ("[ sparql:bound 1 ]".to_owned(), "true"),
        (
            format!("[ sparql:coalesce ( {UNBOUND} {FAILING} ( 1 2 ) \"ok\" 3 ) ]"),
            "\"ok\"",
        ),
        (format!("[ sparql:if ( true 1 {FAILING} ) ]"), "1"),
        (format!("[ sparql:if ( \"\" {FAILING} 2 ) ]"), "2"),
        (format!("[ sparql:logical-and ( false {FAILING} ) ]"), "false"),
        (format!("[ sparql:logical-and ( {UNBOUND} 0 ) ]"), "false"),
        (format!("[ sparql:logical-or ( {FAILING} true ) ]"), "true"),
        (format!("[ sparql:logical-or ( 1 {UNBOUND} ) ]"), "true"),
        ("[ sparql:logical-and ( 1 \"a\" ) ]".to_owned(), "true"),
        ("[ sparql:logical-or ( 0 \"\" ) ]".to_owned(), "false"),
    ] {
        assert_eq!(evaluate(&expr, &graph, Some("c")).as_deref(), Ok(nodes), "{expr}");
    }
}

#[test]
fn an_error_of_sparql_is_a_failure() {
    let graph = [DATA, FUNCTIONS].concat();
    for (expr, message) in [
        ("[ sparql:divide ( 1 0 ) ]".to_owned(), "has no value"),
        ("[ sparql:abs ( ( -1 -2 ) ) ]".to_owned(), "the one at 0 got 2"),
        (format!("[ sparql:plus ( {UNBOUND} {FAILING} ) ]"), "sparql:abs"),
        (format!("[ sparql:bound {FAILING} ]"), "sparql:abs"),
        (
            format!("[ sparql:coalesce ( {UNBOUND} {UNBOUND} ) ]"),
            "sparql:coalesce",
        ),
        (format!("[ sparql:coalesce ( {UNBOUND} {FAILING} ) ]"), "sparql:abs"),
        ("[ sparql:coalesce () ]".to_owned(), "sparql:coalesce"),
        (format!("[ sparql:if ( true {UNBOUND} 2 ) ]"), "sparql:if"),
        (format!("[ sparql:if ( {UNBOUND} 1 2 ) ]"), "sparql:if"),
        ("[ sparql:if ( :a 1 2 ) ]".to_owned(), "sparql:if"),
        (
            format!("[ sparql:logical-and ( true {UNBOUND} ) ]"),
            "sparql:logical-and",
        ),
        (format!("[ sparql:logical-or ( {FAILING} false ) ]"), "sparql:abs"),
        // A limit of the processor is not an error of SPARQL
        ("[ :up ( 1 ) ]".to_owned(), "levels deep"),
        ("[ sparql:coalesce ( [ :up ( 1 ) ] 2 ) ]".to_owned(), "levels deep"),
    ] {
        let error = evaluate(&expr, &graph, Some("c")).unwrap_err();
        assert!(error.contains(message), "{expr}: {error}");
    }
}

#[test]
fn ill_formed_calls_are_errors() {
    for expr in [
        "[ sparql:nope ( 1 ) ]",
        "[ sparql:abs ( 1 2 ) ]",
        "[ sparql:plus ( 1 ) ]",
        "[ sparql:abs 1, 2 ]",
        "[ sparql:abs 1 ; sparql:ceil 1 ]",
    ] {
        let error = evaluate(expr, DATA, None).unwrap_err();
        assert!(error.starts_with("parse"), "{expr}: {error}");
    }

    // A shapes graph can import the declarations of the functions, but cannot change one
    let declared = "
        @prefix sparql: <http://www.w3.org/ns/sparql#> .
        sparql:abs a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression";
    let imported = evaluate("[ sparql:abs -1 ]", &format!("{declared} ."), None);
    assert_eq!(imported.as_deref(), Ok("1"));
    let changed = format!("{declared} ; sh:bodyExpression 1 .");
    assert!(ShaclParser::new(parse(&changed)).parse().is_err());
}

#[test]
fn validation_calls_functions_of_sparql_and_writes_them_back() {
    for (shape, expected) in [
        (
            "sh:targetNode :c ; sh:expression [ sparql:less-than ( [ shnex:pathValues :age ] 18 ) ]",
            true,
        ),
        (
            "sh:targetNode :d ; sh:expression [ sparql:less-than ( [ shnex:pathValues :age ] 18 ) ]",
            false,
        ),
        (
            "sh:targetNode :c ; sh:property [ sh:path :next ; sh:hasValue 18 ;
                sh:values [ sparql:plus ( [ shnex:pathValues :age ] 1 ) ] ]",
            true,
        ),
        (
            "sh:targetNode :c ; sh:nodeKind sh:Literal ; sh:deactivated [ sparql:equals ( 1 1.0 ) ]",
            true,
        ),
    ] {
        let graph = format!("{DATA} :S a sh:NodeShape ; {shape} .");
        assert_eq!(conforms(&graph, &ShaclConfig::default()), expected, "{shape}");
        let turtle = rewritten(&graph);
        let graph = format!(
            "{turtle}
{PREFIXES}{DATA}"
        );
        assert_eq!(conforms(&graph, &ShaclConfig::default()), expected, "{turtle}");
    }
}
