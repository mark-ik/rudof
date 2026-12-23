//! Tests of the execution of rules that the W3C test suite does not cover.

#![cfg(all(feature = "sparql", not(target_family = "wasm")))]

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::rules::engine::Execution;
use crate::rules::{RuleSelection, RulesError, infer, infer_with};
use oxrdf::{Graph, Literal, NamedNode, Triple};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_impl::ReaderMode;
use sparql_service::RdfData;

const PREFIXES: &str = "prefix sh: <http://www.w3.org/ns/shacl#>
prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>
prefix : <http://example.org/>
";

fn rdf(graph: &str) -> RdfData {
    RdfData::from_str(
        &format!("{PREFIXES}{graph}"),
        &RDFFormat::Turtle,
        None,
        &ReaderMode::Strict,
    )
    .unwrap()
}

fn compile(graph: &str) -> IRSchema {
    IRSchema::compile(&ShaclParser::new(rdf(graph)).parse().unwrap()).unwrap()
}

fn ex(local: &str) -> NamedNode {
    NamedNode::new_unchecked(format!("http://example.org/{local}"))
}

fn graph(triples: &[(&str, &str, Literal)]) -> Graph {
    triples
        .iter()
        .map(|(s, p, o)| Triple::new(ex(s), ex(p), o.clone()))
        .collect()
}

/// A rule set that reads the default values of `:area`, from `sh:expectedPredicate`. The path is not
/// just `:area`, for which an expression derives the values itself.
const EXPECTED_AREA: &str = r#"
:RectangleShape a sh:NodeShape ;
  sh:targetClass :Rectangle ;
  sh:property [ sh:path :area ; sh:defaultValue 1 ] ;
  sh:rule [
    a sh:TripleRule ;
    sh:expectedPredicate :area ;
    sh:predicate :hasArea ;
    sh:object [ <http://www.w3.org/ns/shacl-node-expr#pathValues> [ sh:alternativePath ( :area :size ) ] ] ;
  ] .
:a a :Rectangle .
:b a :Rectangle ; :area 20 .
"#;

#[test]
fn derived_triples_are_visible_but_not_inferred() {
    let schema = compile(EXPECTED_AREA);
    let inferred = infer(&schema, &rdf(EXPECTED_AREA)).unwrap().into_graph();
    let expected = graph(&[("a", "hasArea", Literal::from(1)), ("b", "hasArea", Literal::from(20))]);
    assert_eq!(inferred, expected);
}

#[test]
fn derived_triples_need_an_expected_predicate() {
    let shapes = EXPECTED_AREA.replace("sh:expectedPredicate :area ;", "");
    let schema = compile(&shapes);
    let inferred = infer(&schema, &rdf(&shapes)).unwrap().into_graph();
    assert_eq!(inferred, graph(&[("b", "hasArea", Literal::from(20))]));
}

#[test]
fn derived_triples_that_rules_infer_are_kept() {
    let shapes = format!(
        "{EXPECTED_AREA}
:AreaRule a sh:TripleRule ; sh:subject :a ; sh:predicate :area ; sh:object 1 ."
    );
    let schema = compile(&shapes);
    let inferred = infer(&schema, &rdf(&shapes)).unwrap().into_graph();
    let expected = graph(&[
        ("a", "area", Literal::from(1)),
        ("a", "hasArea", Literal::from(1)),
        ("b", "hasArea", Literal::from(20)),
    ]);
    assert_eq!(inferred, expected);
}

const RULE_SETS: &str = r#"
:Rule1 a sh:TripleRule ; sh:subject :a ; sh:predicate :p ; sh:object 1 .
:Rule2 a sh:TripleRule ; sh:subject :a ; sh:predicate :q ; sh:object 2 .
:RuleSet1 a sh:RuleSet ; sh:hasRule :Rule1 ; sh:includesRuleSet :RuleSet2 .
:RuleSet2 a sh:RuleSet ; sh:hasRule :Rule2 .
"#;

fn select(rule_sets: &[&str]) -> RuleSelection {
    RuleSelection::RuleSets(rule_sets.iter().map(|r| Object::iri(IriS::new_unchecked(r))).collect())
}

#[test]
fn a_rule_set_runs_its_rules_and_those_it_includes() {
    let schema = compile(RULE_SETS);
    let data = rdf(RULE_SETS);
    let only2 = infer_with(&schema, &data, &select(&["http://example.org/RuleSet2"])).unwrap();
    assert_eq!(only2.into_graph(), graph(&[("a", "q", Literal::from(2))]));
    let both = infer_with(&schema, &data, &select(&["http://example.org/RuleSet1"])).unwrap();
    assert_eq!(
        both.into_graph(),
        graph(&[("a", "p", Literal::from(1)), ("a", "q", Literal::from(2))])
    );
}

#[test]
fn an_unknown_rule_set_is_a_failure() {
    let schema = compile(RULE_SETS);
    let result = infer_with(&schema, &rdf(RULE_SETS), &select(&["http://example.org/Missing"]));
    assert!(matches!(result, Err(RulesError::UnknownRuleSet(_))), "{result:?}");
}

#[test]
fn a_rule_that_never_stops_is_a_failure() {
    let shapes = r#"
:Counter a sh:SPARQLRule ;
  sh:construct "CONSTRUCT { [] <http://example.org/p> 1 } WHERE { }" ."#;
    let schema = compile(shapes);
    let rules: Vec<_> = schema.rules().rules.iter().collect();
    let result = Execution::new(&schema, Graph::new()).with_max_iterations(5).run(&rules);
    assert!(matches!(result, Err(RulesError::MaxIterations(5))), "{result:?}");
}

#[test]
fn the_nodes_that_name_a_shape_are_focus_nodes_of_its_rules() {
    // A rule can name a shape too
    let shapes = "
:S a sh:NodeShape ; sh:rule [ a sh:TripleRule ; sh:predicate :p ; sh:object 1 ] .
:NameRule a sh:TripleRule ; sh:subject :b ; sh:predicate sh:shape ; sh:object :S .
:a sh:shape :S .
";
    let mut inferred = infer(&compile(shapes), &rdf(shapes)).unwrap().into_graph();
    let named = Triple::new(
        ex("b"),
        NamedNode::new_unchecked("http://www.w3.org/ns/shacl#shape"),
        ex("S"),
    );
    assert!(inferred.remove(&named));
    assert_eq!(
        inferred,
        graph(&[("a", "p", Literal::from(1)), ("b", "p", Literal::from(1))])
    );
}

#[test]
fn the_conditions_of_a_shape_do_not_restrict_its_rules() {
    let shapes = ":S a sh:NodeShape ; sh:targetNode :a ; sh:condition [ sh:nodeKind sh:Literal ] ;
        sh:rule [ a sh:TripleRule ; sh:predicate :p ; sh:object 1 ] .";
    let inferred = infer(&compile(shapes), &rdf(shapes)).unwrap().into_graph();
    assert_eq!(inferred, graph(&[("a", "p", Literal::from(1))]));
}

#[test]
fn a_condition_of_a_rule_brings_all_its_superclasses_that_are_shapes() {
    // :Middle is not a shape
    let shapes = "
:S a sh:NodeShape ; sh:targetNode :a, :b ;
  sh:rule [ a sh:TripleRule ; sh:condition :Sub ; sh:predicate :p ; sh:object 1 ] .
:Sub a sh:ShapeClass ; rdfs:subClassOf :Middle .
:Middle a rdfs:Class ; rdfs:subClassOf :Super .
:Super a sh:ShapeClass ; sh:property [ sh:path :q ; sh:minCount 1 ] .
:a :q 1 .
";
    let inferred = infer(&compile(shapes), &rdf(shapes)).unwrap().into_graph();
    assert_eq!(inferred, graph(&[("a", "p", Literal::from(1))]));
}

#[test]
fn the_queries_of_a_rule_read_the_graph() {
    let shapes = r#"
:S a sh:NodeShape ; sh:targetNode :a, :b ; sh:rule [ a sh:TripleRule ;
    sh:condition [ sh:sparql [ sh:select "SELECT $this WHERE { $this <http://example.org/hidden> true }" ] ] ;
    sh:predicate :total ;
    sh:object [ sh:select "SELECT (SUM(?n) AS ?total) WHERE { $this <http://example.org/n> ?n }" ] ] .
:a :n 1, 2 .
:b :n 3 ; :hidden true .
"#;
    let inferred = infer(&compile(shapes), &rdf(shapes)).unwrap().into_graph();
    assert_eq!(inferred, graph(&[("a", "total", Literal::from(3))]));
}
