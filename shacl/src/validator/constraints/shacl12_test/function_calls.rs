//! The functions of a shapes graph that its SPARQL queries call.

use super::functions::evaluate;
use super::{conforms, edition, parse, results, try_reports};
use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::validator::{ShaclConfig, ShaclEdition};

const PREFIXES: &str = "
    prefix owl: <http://www.w3.org/2002/07/owl#>
    :g a owl:Ontology ; sh:declare
        [ sh:prefix 'ex' ; sh:namespace 'http://example.org/'^^xsd:anyURI ],
        [ sh:prefix 'rdf' ; sh:namespace 'http://www.w3.org/1999/02/22-rdf-syntax-ns#'^^xsd:anyURI ],
        [ sh:prefix 'xsd' ; sh:namespace 'http://www.w3.org/2001/XMLSchema#'^^xsd:anyURI ] .
";

fn function(name: &str, parameters: &str, body: &str) -> String {
    format!(
        "{name} a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression ;
             sh:parameter {parameters} ; sh:bodyExpression {body} .\n"
    )
}

fn functions() -> String {
    let one = "[ sh:path shnex:arg0 ]";
    [
        PREFIXES,
        &function(":same", one, "[ shnex:arg 0 ]"),
        &function(
            ":second",
            &format!("{one}, [ sh:path shnex:arg1 ; sh:optional true ]"),
            "[ sh:sparqlExpr 'COALESCE($arg1, 0)' ]",
        ),
        &function(
            ":count",
            one,
            "[ sh:select 'SELECT (COUNT(?x) AS ?n) WHERE { ?x a $arg0 }' ]",
        ),
        &function(
            ":depth",
            one,
            "[ sh:select 'SELECT (IF(BOUND(?p), 1 + ex:depth(?p), 0) AS ?n) WHERE { OPTIONAL { $arg0 ex:parent ?p } }' ]",
        ),
        &function(":loop", one, "[ sh:sparqlExpr 'ex:loop($arg0) # a comment' ]"),
        ":c :parent :b . :b :parent :a . :i a :C . :j a :C .\n",
    ]
    .concat()
}

/// The value of a SPARQL expression, or nothing if it is an error.
fn value(expression: &str) -> Result<String, String> {
    evaluate(&format!("[ sh:sparqlExpr '{expression}' ]"), &functions(), None)
}

#[test]
fn a_query_calls_a_function_with_the_values_of_its_arguments() {
    for (expression, expected) in [
        ("ex:same(1 + 1)", "2"),
        ("ex:same(TRIPLE(ex:s, ex:p, 1))", "triple"),
        ("ex:count(ex:C) + ex:count(ex:D)", "2"),
        ("ex:depth(ex:c) * 10 + ex:depth(ex:a)", "20"),
        ("ex:same(ex:same(ex:depth(ex:b)))", "1"),
        // An error, and a blank node
        ("ex:same(1/0)", ""),
        ("ex:same(BNODE())", ""),
        // Only an optional argument can be an error or missing
        ("ex:second(1, 2)", "2"),
        ("ex:second(1, 1/0)", "0"),
        ("ex:second(1)", "0"),
        ("ex:second(1/0, 2)", ""),
        ("ex:second(1, BNODE())", ""),
        // SPARQL has this function already
        ("xsd:integer(\"1\")", "1"),
        // The query runs more than once, but at one time
        ("IF(SAMETERM(ex:same(NOW()), NOW()), 1, 0)", "1"),
    ] {
        assert_eq!(value(expression).as_deref(), Ok(expected), "{expression}");
    }
}

#[test]
fn a_query_does_not_need_the_calls_that_it_does_not_reach() {
    assert_eq!(value("COALESCE(ex:same(1), ex:loop(1))").as_deref(), Ok("1"));
    let sum = "SELECT (SUM(COALESCE(ex:same(?x), ex:loop(?x))) AS ?n) WHERE { VALUES ?x { 1 2 3 } }";
    let sum = evaluate(&format!("[ sh:select '{sum}' ]"), &functions(), None);
    assert_eq!(sum.as_deref(), Ok("6"));
}

#[test]
fn calls_without_a_value_are_failures() {
    let graph = "SELECT (ex:count(ex:C) AS ?n) WHERE { GRAPH ?g { FILTER(ex:same(true)) } }";
    for (expr, error) in [
        ("[ sh:sparqlExpr 'ex:loop(1)' ]", "levels deep"),
        ("[ sh:sparqlExpr 'ex:same(RAND())' ]", "random"),
        ("[ sh:sparqlExpr 'ex:unknown(1)' ]", "unknown"),
        (&format!("[ sh:select '{graph}' ]"), "GRAPH clause"),
    ] {
        let result = evaluate(expr, &functions(), None);
        assert!(matches!(&result, Err(e) if e.contains(error)), "{expr}: {result:?}");
    }
}

#[test]
fn constraints_call_functions() {
    let select = "sh:sparql [ sh:select
        'SELECT $this ?value WHERE { $this ex:parent* ?value FILTER(ex:depth(?value) > 0) }' ]";
    let ask = ":deepest 1 . :Deepest a sh:ConstraintComponent ; sh:parameter [ sh:path :deepest ] ;
        sh:validator [ a sh:SPARQLAskValidator ; sh:ask 'ASK { FILTER(ex:depth($value) <= $deepest) }' ]";
    for (constraint, expected) in [
        (select, vec!["c SPARQL b Violation", "c SPARQL c Violation"]),
        (ask, vec!["c Deepest c Violation"]),
    ] {
        let graph = format!(
            "{} :S a sh:NodeShape ; sh:targetNode :a, :c ; {constraint} .",
            functions()
        );
        assert_eq!(results(&graph), expected, "{constraint}");
    }
}

#[test]
fn a_shape_that_depends_on_itself_through_a_query_is_refused() {
    let conforms = "[ shnex:exists [ shnex:nodes [ shnex:arg 0 ] ; shnex:filterShape :S ] ]";
    let functions = [
        PREFIXES,
        &function(":conforms", "[ sh:path shnex:arg0 ]", conforms),
        &function(
            ":indirect",
            "[ sh:path shnex:arg0 ]",
            "[ sh:sparqlExpr 'ex:conforms($arg0)' ]",
        ),
    ]
    .concat();
    for constraint in [
        "sh:expression [ sh:sparqlExpr 'ex:indirect($value)' ]",
        "sh:sparql [ sh:select 'SELECT $this WHERE { FILTER(!ex:indirect($this)) }' ]",
    ] {
        let graph = format!("{functions} :S a sh:NodeShape ; {constraint} .");
        let ast = ShaclParser::new(parse(&graph)).parse().unwrap();
        let error = IRSchema::compile(&ast).unwrap_err().to_string();
        assert!(error.contains("negative cycles"), "{constraint}: {error}");
    }
}

#[test]
fn the_path_replaces_its_variable_in_a_property_shape_only() {
    let data = ":a :p 1 {| :sure false |}, 2 ; :q 3 {| :sure false |} .";
    let query = "SELECT $this ?value WHERE { << $this $PATH ?value >> ex:sure false }";
    for (path, expected) in [
        ("a sh:PropertyShape ; sh:path :p", vec!["a SPARQL 1 Violation"]),
        // The variable of a node shape stays unbound
        ("a sh:NodeShape", vec!["a SPARQL 1 Violation", "a SPARQL 3 Violation"]),
    ] {
        let shape = format!(":S {path} ; sh:targetNode :a ; sh:sparql [ sh:select '{query}' ] .");
        assert_eq!(results(&format!("{PREFIXES} {data} {shape}")), expected, "{path}");
    }
}

#[test]
fn a_blank_node_of_a_query_is_the_same_node_in_a_triple_term() {
    let graph = |class: &str| {
        format!(
            "{PREFIXES} :a :p :b {{| :sure false |}}, :c . {class} a :C .
             :S a sh:NodeShape ; sh:targetNode :a ; sh:sparql [ sh:select
                 'SELECT $this WHERE {{ ?r rdf:reifies <<( $this ex:p _:o )>> . _:o a ex:C }}' ] ."
        )
    };
    assert_eq!(results(&graph(":b")), ["a SPARQL a Violation"]);
    assert!(results(&graph(":c")).is_empty());
}

#[test]
fn only_shacl_1_0_binds_the_current_shape() {
    let graph = format!(
        "{PREFIXES} :S a sh:NodeShape ; sh:targetNode :a ;
             sh:sparql [ sh:select 'SELECT $this WHERE {{ FILTER(SAMETERM($currentShape, ex:S)) }}' ] ."
    );
    assert!(!conforms(&graph, &edition(ShaclEdition::V1_0)));
    assert!(conforms(&graph, &edition(ShaclEdition::V1_2)));

    // The data of these reports has no graph for the shapes
    let graph = graph.replace("$currentShape, ex:S", "$shapesGraph, ex:g");
    for report in try_reports(&graph, &edition(ShaclEdition::V1_0)) {
        assert!(report.is_err());
    }
    assert!(conforms(&graph, &ShaclConfig::default()));
}
