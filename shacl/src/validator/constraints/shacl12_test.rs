//! What SHACL 1.2 changes or adds, where the W3C suite has no test for it.

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::types::Severity;
use crate::validator::processor::{DataValidation, ShaclProcessor};
use crate::validator::report::{ValidationReport, ValidationResult};
use crate::validator::{ShaclConfig, ShaclEdition, ShaclValidationMode};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{NeighsRDF, RDFFormat};
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use sparql_service::RdfData;

const PREFIXES: &str = "
prefix sh: <http://www.w3.org/ns/shacl#>
prefix shnex: <http://www.w3.org/ns/shacl-node-expr#>
prefix xsd: <http://www.w3.org/2001/XMLSchema#>
prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>
prefix : <http://example.org/>
";

/// The report of each engine for a graph that holds both the shapes and the data.
fn reports(graph: &str, config: &ShaclConfig) -> [ValidationReport; 2] {
    let rdf = RdfData::from_str(
        &format!("{PREFIXES}{graph}"),
        &RDFFormat::Turtle,
        None,
        &ReaderMode::Strict,
    )
    .unwrap();
    let schema: IRSchema = ShaclParser::new(rdf.clone()).parse().unwrap().try_into().unwrap();
    [ShaclValidationMode::Native, ShaclValidationMode::Sparql].map(|mode| {
        let mut validator: DataValidation = rdf.clone().into();
        validator.validate(&schema, &mode, config).unwrap()
    })
}

/// Whether the data conforms, on which both engines have to agree.
fn conforms(graph: &str, config: &ShaclConfig) -> bool {
    let [native, sparql] = reports(graph, config);
    assert_eq!(native.conforms(), sparql.conforms(), "{graph}");
    native.conforms()
}

fn edition(edition: ShaclEdition) -> ShaclConfig {
    ShaclConfig::default().with_edition(edition)
}

/// `:a` fails `:Inner`, whose results have the severity `severity`.
fn nested_severity(severity: &str) -> String {
    format!(
        ":Outer a sh:NodeShape ; sh:targetNode :a ; sh:node :Inner .
         :Inner a sh:NodeShape ; sh:severity {severity} ; sh:class :C .
         :a a :D ."
    )
}

#[test]
fn a_debug_result_of_a_nested_shape_keeps_a_node_from_conforming_only_in_1_0() {
    let graph = nested_severity("sh:Debug");
    assert!(!conforms(&graph, &edition(ShaclEdition::V1_0)));
    assert!(conforms(&graph, &edition(ShaclEdition::V1_2)));
    assert!(!conforms(&nested_severity("sh:Info"), &edition(ShaclEdition::V1_2)));
}

#[test]
fn the_callers_conformance_disallows_also_applies_to_nested_shapes() {
    let config = ShaclConfig::default().with_conformance_disallows(Some(vec![Severity::Violation]));
    assert!(conforms(&nested_severity("sh:Warning"), &config));
    assert!(!conforms(&nested_severity("sh:Violation"), &config));
}

#[test]
fn a_report_that_conforms_is_written_with_its_results() {
    let config = ShaclConfig::default().with_conformance_disallows(Some(vec![Severity::Violation]));
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:severity sh:Warning ; sh:class :C . :a a :D .";
    for report in reports(graph, &config) {
        assert!(report.conforms());
        assert_eq!(report.results().len(), 1);
        assert_eq!(report.conformance_disallows(), [IriS::from(Severity::Violation)]);

        let mut written = OxigraphInMemory::new();
        report.to_rdf(&mut written).unwrap();
        let conforms = ShaclVocab::sh_conforms().into();
        let node = written
            .triples_with_predicate(&conforms)
            .unwrap()
            .next()
            .unwrap()
            .subject;
        let read = ValidationReport::parse(&mut written, node.into()).unwrap();
        assert_eq!(read, report);
    }
}

#[test]
fn a_filter_shape_looks_at_the_node_and_not_at_the_focus_nodes_of_the_results() {
    // The result of the inner property shape is about :c, reached from :a
    let graph = ":S a sh:NodeShape ; sh:targetNode :s ;
             sh:expression [ shnex:exists [ shnex:filterShape :F ; shnex:nodes [ shnex:pathValues :p ] ] ] .
         :F a sh:NodeShape ; sh:property [ sh:path :q ; sh:property [ sh:path :r ; sh:minCount 1 ] ] .
         :s :p :a . :a :q :c .";
    assert!(!conforms(graph, &ShaclConfig::default()));
    assert!(conforms(&format!("{graph} :c :r 1 ."), &ShaclConfig::default()));
}

/// The results of a graph as `focus component value severity "message"@lang…`, sorted, on which both
/// engines have to agree. Names are local, and what a result does not have is left out. Messages that
/// the validator makes up are left out too.
fn results(graph: &str) -> Vec<String> {
    let [native, sparql] = reports(graph, &ShaclConfig::default()).map(|report| {
        let mut results: Vec<_> = report.results().iter().map(summary).collect();
        results.sort();
        results
    });
    assert_eq!(native, sparql, "{graph}");
    native
}

fn summary(result: &ValidationResult) -> String {
    let local = |object: &Object| match object {
        Object::Triple { .. } => "triple".to_owned(),
        Object::Literal(literal) if literal.numeric_value().is_some() => literal.lexical_form().to_owned(),
        _ => {
            let text = object.to_string();
            text.rsplit(['#', '/']).next().unwrap().trim_end_matches('>').to_owned()
        },
    };
    let mut parts = vec![local(result.focus_node()), local(result.constraint_component())];
    parts.extend(result.value().map(local));
    parts.push(result.severity().to_string());
    let mut messages: Vec<_> = result.message().iter_literals().map(|m| m.to_string()).collect();
    messages.retain(|m| m.contains("own"));
    messages.sort();
    parts.extend(messages);
    parts.join(" ").replace("ConstraintComponent", "")
}

#[test]
fn a_reifier_declares_for_one_constraint_only() {
    let shape = |class: &str| {
        format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:severity sh:Info ; sh:message \"own shape\" ;
                sh:class :C, :D {class} . :a :p :b ."
        )
    };
    assert_eq!(
        results(&shape(
            "{| sh:severity sh:Warning ; sh:message \"own class\"@en, \"own Klasse\"@de |}"
        )),
        [
            "a Class a Info \"own shape\"",
            "a Class a Warning \"own Klasse\"@de \"own class\"@en"
        ]
    );
    assert_eq!(
        results(&shape("{| sh:deactivated true |}")),
        ["a Class a Info \"own shape\""]
    );
    assert_eq!(results(&shape("{| sh:deactivated false |}")).len(), 2);
}

#[test]
fn a_shape_message_replaces_the_one_that_the_validator_makes_up() {
    for report in reports(
        ":S a sh:NodeShape ; sh:targetNode :a ; sh:message \"own\"@en ; sh:class :C ; sh:equals :p . :a :p :b .",
        &ShaclConfig::default(),
    ) {
        assert_eq!(report.results().len(), 3);
        for result in report.results() {
            assert_eq!(result.message().messages().len(), 1, "{}", result.message());
        }
    }
}

#[test]
fn a_reifier_of_any_parameter_declares_for_the_whole_constraint() {
    let graph = ":S a sh:NodeShape ; sh:targetNode \"b\" ;
        sh:pattern \"A\" ; sh:flags \"i\" {| sh:severity sh:Warning |} .";
    assert_eq!(results(graph), ["\"b\" Pattern \"b\" Warning"]);
}

#[test]
fn a_reified_deactivation_can_read_the_focus_node() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b ;
             sh:class :C {| sh:deactivated [ shnex:exists [ shnex:pathValues :off ] ] |} ;
             sh:property :P {| sh:deactivated [ shnex:exists [ shnex:pathValues :off ] ] |} .
         :P sh:path :p ; sh:minCount 1 .
         :a :off 1 .";
    assert_eq!(results(graph), ["b Class b Violation", "b MinCount Violation"]);
}

#[test]
fn two_severities_for_one_constraint_are_an_error() {
    let graph = format!(
        "{PREFIXES} :S a sh:NodeShape ; sh:targetNode :a ;
            sh:pattern \"b\" {{| sh:severity sh:Info |}} ; sh:flags \"i\" {{| sh:severity sh:Warning |}} ."
    );
    let rdf = RdfData::from_str(&graph, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap();
    assert!(ShaclParser::new(rdf).parse().is_err());
}

#[test]
fn a_sparql_constraint_declares_its_own_severity_and_deactivation() {
    let constraint = |own: &str, reified: &str| {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:message \"own shape\" ;
                sh:sparql :Q {reified} . :Q {own} sh:select \"SELECT $this {{ $this :p ?o }}\" ;
                sh:prefixes [ sh:declare [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] ] .
             :a :p :b ."
        );
        let sparql = |config| {
            reports(&graph, config)[1]
                .results()
                .iter()
                .map(summary)
                .collect::<Vec<_>>()
        };
        sparql(&ShaclConfig::default())
    };
    let severity = "{| sh:severity sh:Warning ; sh:message \"own reifier\" |}";
    assert_eq!(constraint("", ""), ["a SPARQL a Violation \"own shape\""]);
    assert_eq!(constraint("", severity), ["a SPARQL a Warning \"own reifier\""]);
    assert_eq!(
        constraint("sh:severity sh:Info ; sh:message \"own query\" ;", severity),
        ["a SPARQL a Info \"own query\""]
    );
    assert!(constraint("", "{| sh:deactivated true |}").is_empty());
    assert!(constraint("sh:deactivated true ;", "").is_empty());
    assert!(constraint("sh:deactivated [ shnex:exists [ shnex:pathValues :p ] ] ;", "").is_empty());
    assert_eq!(
        constraint("sh:deactivated [ shnex:exists [ shnex:pathValues :q ] ] ;", "").len(),
        1
    );
}

#[test]
fn a_list_of_classes_datatypes_or_node_kinds_allows_each_of_them() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:property :P1, :P2, :P3 .
         :P1 sh:path :p ; sh:class ( :C :D ) .
         :P2 sh:path :q ; sh:datatype ( xsd:integer rdf:langString ) .
         :P3 sh:path :p, :q ; sh:nodeKind ( sh:IRI sh:TripleTerm ) .
         :D1 rdfs:subClassOf :D .
         :a :p :c, :d, :e, <<( :a :b :c )>> ; :q 1, \"x\"@en, \"x\", \"x\"^^xsd:integer .
         :c a :C . :d a :D1 . :e a :E .";
    // Two values of sh:path are not allowed, so sh:nodeKind has a shape for each property
    let graph = graph.replace(
        ":P3 sh:path :p, :q ;",
        ":S sh:property :P4 . :P4 sh:path :q ; sh:nodeKind sh:Literal . :P3 sh:path :p ;",
    );
    assert_eq!(
        results(&graph),
        [
            "a Class e Violation",
            "a Class triple Violation",
            "a Datatype \"x\" Violation",
            "a Datatype \"x\"^^xsd:integer Violation",
        ]
    );
    let kinds = |kinds: &str| {
        let shape = format!(
            ":S a sh:NodeShape ; sh:targetObjectsOf :p ; sh:nodeKind {kinds} .
                :a :p :b, [], 1, <<( :a :b :c )>> ."
        );
        results(&shape).len()
    };
    assert_eq!(kinds("sh:TripleTerm"), 3);
    assert_eq!(kinds("sh:BlankNodeOrIRI"), 2);
    assert_eq!(kinds("( sh:BlankNode sh:IRI )"), 2);
    assert_eq!(kinds("( sh:BlankNode sh:IRI sh:Literal sh:TripleTerm )"), 0);
}

#[test]
fn a_value_type_that_is_not_an_iri_or_a_list_of_them_is_an_error() {
    for constraint in [
        "sh:class [ a rdfs:Class ]",
        "sh:class ( :C 1 )",
        "sh:datatype \"xsd:string\"",
        "sh:nodeKind sh:Triple",
        "sh:nodeKind ( sh:IRI :Node )",
    ] {
        let graph = format!("{PREFIXES} :S a sh:NodeShape ; sh:targetNode :a ; {constraint} .");
        let rdf = RdfData::from_str(&graph, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap();
        assert!(ShaclParser::new(rdf).parse().is_err(), "{constraint}");
    }
}

#[test]
fn constraints_on_two_properties_follow_a_property_path() {
    let data = ":a :p 1, 2, 3 ; :b [ :c 2, 3, 4 ] .";
    let violations = |constraint: &str| {
        results(&format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; {constraint} ( :b :c ) ] . {data}"
        ))
    };
    assert_eq!(
        violations("sh:equals"),
        ["a Equals 1 Violation", "a Equals 4 Violation"]
    );
    assert_eq!(violations("sh:subsetOf"), ["a SubsetOf 1 Violation"]);
    assert_eq!(
        violations("sh:disjoint"),
        ["a Disjoint 2 Violation", "a Disjoint 3 Violation"]
    );
    // One result for each pair of values
    assert_eq!(
        violations("sh:lessThan"),
        [
            "a LessThan 2 Violation",
            "a LessThan 3 Violation",
            "a LessThan 3 Violation"
        ]
    );
    assert_eq!(violations("sh:lessThanOrEquals"), ["a LessThanOrEquals 3 Violation"]);
}

#[test]
fn a_focus_node_or_a_value_node_of_a_pair_constraint_can_be_any_term() {
    // The value node is the focus node itself, and a literal has no properties
    let graph = ":S a sh:NodeShape ; sh:targetNode 1, :a ; sh:equals :self . :a :self :a .";
    assert_eq!(results(graph), ["1 Equals 1 Violation"]);
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:disjoint :q ; sh:equals :q ] .
         :a :p _:b, <<( :a :p :b )>> ; :q _:b, <<( :a :p :b )>> .";
    assert_eq!(results(graph).len(), 2);
}

#[test]
fn values_are_compared_as_sparql_compares_them() {
    let less = |a: &str, b: &str| {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:lessThan :q ] . :a :p {a} ; :q {b} ."
        );
        let pair = results(&graph).is_empty();
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:maxExclusive {b} ] . :a :p {a} ."
        );
        assert_eq!(results(&graph).is_empty(), pair, "{a} < {b}");
        pair
    };
    assert!(less("\"9\"^^xsd:int", "10"));
    assert!(less("9", "1e300"));
    assert!(less("\"a\"@en", "\"b\"@en"));
    assert!(less(
        "\"2026-01-01T12:00:00Z\"^^xsd:dateTime",
        "\"2026-01-01T09:00:00-05:00\"^^xsd:dateTime"
    ));
    assert!(less("\"0999-12-31\"^^xsd:date", "\"12026-01-01\"^^xsd:date"));
    assert!(!less("10", "\"9\"^^xsd:int"));
    assert!(!less("1", "\"2\""));
    assert!(!less("\"a\"@en", "\"b\"@de"));
    assert!(!less("\"NaN\"^^xsd:double", "1"));
}
