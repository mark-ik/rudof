//! What SHACL 1.2 changes or adds, where the W3C suite has no test for it.

mod closed;
mod condition;
mod derived;
mod explicit_target;
#[cfg(feature = "sparql-constraints")]
mod function_calls;
mod functions;
#[cfg(feature = "sparql-constraints")]
mod prefixes;
mod reifier_shape;
#[cfg(feature = "sparql-constraints")]
mod sparql_functions;
mod values;

use crate::error::ValidationError;
use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::types::Severity;
use crate::validator::processor::{CachedDataValidation, DataValidation, GraphValidation, ShaclProcessor};
use crate::validator::report::{ValidationReport, ValidationResult};
use crate::validator::store::Graph;
use crate::validator::{FetchStrategy, ShaclConfig, ShaclEdition, ShaclValidationMode};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{NeighsRDF, RDFFormat};
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use rudof_rdf_sink::{GraphSink, TriplesSink};
use sparql_service::RdfData;
use std::sync::{Arc, Mutex};

const PREFIXES: &str = "
prefix sh: <http://www.w3.org/ns/shacl#>
prefix shnex: <http://www.w3.org/ns/shacl-node-expr#>
prefix xsd: <http://www.w3.org/2001/XMLSchema#>
prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>
prefix : <http://example.org/>
";

fn parse(graph: &str) -> RdfData {
    RdfData::from_str(
        &format!("{PREFIXES}{graph}"),
        &RDFFormat::Turtle,
        None,
        &ReaderMode::Strict,
    )
    .unwrap()
}

/// The report of each engine for a graph that holds both the shapes and the data, and of the native
/// engine if it fetches the data ahead or tells the valid from the invalid triples.
fn try_reports(graph: &str, config: &ShaclConfig) -> [Result<ValidationReport, ValidationError>; 4] {
    let rdf = parse(graph);
    let schema: IRSchema = ShaclParser::new(rdf.clone()).parse().unwrap().try_into().unwrap();
    let validate = |mode, config: &ShaclConfig| {
        let mut validator: DataValidation = rdf.clone().into();
        validator.validate(&schema, &mode, config)
    };
    let ahead = config.clone().with_fetch_strategy(FetchStrategy::ByShape);
    let sink = Arc::new(Mutex::new(GraphSink::new(OxigraphInMemory::new())));
    let tracked = config.clone().with_valid_sink(TriplesSink::new(sink));
    [
        validate(ShaclValidationMode::Native, config),
        validate(ShaclValidationMode::Sparql, config),
        CachedDataValidation::new(rdf.clone()).validate(&schema, &ShaclValidationMode::Native, &ahead),
        GraphValidation::from(Graph::from(rdf.clone())).validate(&schema, &ShaclValidationMode::Native, &tracked),
    ]
}

fn reports(graph: &str, config: &ShaclConfig) -> [ValidationReport; 4] {
    try_reports(graph, config).map(Result::unwrap)
}

/// Whether the data conforms, on which all the reports have to agree.
fn conforms(graph: &str, config: &ShaclConfig) -> bool {
    let [native, others @ ..] = reports(graph, config).map(|report| report.conforms());
    assert!(others.iter().all(|other| *other == native), "{graph}");
    native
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
fn the_results_about_unique_languages_are_the_same_each_time() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:uniqueLang true ] .
         :a :p \"one\"@en, \"two\"@en, \"three\"@en, \"four\"@en, \"eins\"@de, \"zwei\"@de .";
    for report in reports(graph, &ShaclConfig::default()) {
        let messages = report
            .results()
            .iter()
            .map(|it| it.message().get(None).unwrap().clone());
        let expected = [
            r#"Unique lang failed for lang de with values: "eins"@de, "zwei"@de"#,
            r#"Unique lang failed for lang en with values: "four"@en, "one"@en, "three"@en, "two"@en"#,
        ];
        assert_eq!(messages.collect::<Vec<_>>(), expected);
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

/// The results of a graph as `focus component value severity "message"@lang…`, sorted, on which all the
/// reports have to agree. Names are local, and what a result does not have is left out. Messages that
/// the validator makes up are left out too.
fn results(graph: &str) -> Vec<String> {
    let [native, others @ ..] = reports(graph, &ShaclConfig::default()).map(|report| summaries(report.results()));
    for other in others {
        assert_eq!(native, other, "{graph}");
    }
    native
}

fn summaries(results: &[ValidationResult]) -> Vec<String> {
    let mut results: Vec<_> = results.iter().map(summary).collect();
    results.sort();
    results
}

fn local(object: &Object) -> String {
    match object {
        Object::Triple { .. } => "triple".to_owned(),
        Object::Literal(literal) if literal.numeric_value().is_some() => literal.lexical_form().to_owned(),
        _ => {
            let text = object.to_string();
            text.rsplit(['#', '/']).next().unwrap().trim_end_matches('>').to_owned()
        },
    }
}

fn summary(result: &ValidationResult) -> String {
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
fn a_triple_term_has_no_string() {
    for rule in ["sh:pattern \"b\"", "sh:minLength 1", "sh:maxLength 100"] {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetObjectsOf :p ; {rule} .
             :a :p :b, \"b\", <<( :a :p :b )>> ."
        );
        let results = results(&graph);
        assert!(
            results.len() == 1 && results[0].starts_with("triple"),
            "{rule}: {results:?}"
        );
    }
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

/// Whether the shapes graph `:S a sh:NodeShape ; {constraint}` is refused.
fn refused(constraint: &str) -> bool {
    ShaclParser::new(parse(&format!(":S a sh:NodeShape ; {constraint} .")))
        .parse()
        .is_err()
}

#[test]
fn the_list_constraints_need_a_shacl_list() {
    let violations = |constraint: &str| {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetObjectsOf :p ; {constraint} .
             :a :p (), ( 1 ), :extra, \"x\", :none, :open, :cycle, :two .
             :extra rdf:first 1 ; rdf:rest () ; :q 2 .
             :open rdf:first 1 .
             :cycle rdf:first 1 ; rdf:rest [ rdf:first 2 ; rdf:rest :cycle ] .
             :two rdf:first 1, 2 ; rdf:rest () ."
        );
        results(&graph)
            .iter()
            .map(|result| result.split(' ').next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for constraint in [
        "sh:minListLength 0",
        "sh:maxListLength 1",
        "sh:uniqueMembers true",
        "sh:uniqueMembers false",
        "sh:memberShape [ sh:nodeKind sh:Literal ]",
    ] {
        assert_eq!(
            violations(constraint),
            ["\"x\"", "cycle", "none", "open", "two"],
            "{constraint}"
        );
    }
    assert_eq!(violations("sh:minListLength 1").len(), 6);
    assert_eq!(violations("sh:maxListLength 0").len(), 7);
}

#[test]
fn a_result_about_a_list_has_a_detail_for_each_bad_member() {
    let details = |constraint: &str| {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; {constraint} ] .
             :a :p ( 1 :b :b :c 1 1 ) ."
        );
        let [native, others @ ..] = reports(&graph, &ShaclConfig::default()).map(|report| {
            assert_eq!(report.results().len(), 1);
            summaries(report.results()[0].details())
        });
        assert!(others.iter().all(|other| *other == native));
        native
    };
    assert_eq!(
        details("sh:memberShape [ sh:nodeKind sh:IRI ]"),
        ["1 NodeKind 1 Violation"]
    );
    assert_eq!(
        details("sh:uniqueMembers true"),
        ["a UniqueMembers 1 Violation", "a UniqueMembers b Violation"]
    );
    assert!(details("sh:maxListLength 5").is_empty());
}

#[test]
fn a_single_line_has_no_line_break() {
    let violations = |value: &str| {
        results(&format!(
            ":S a sh:NodeShape ; sh:targetObjectsOf :p ; sh:singleLine {value} .
             :a :p \"\\n\", \"a\\rb\", \"a\\u000Bb\", \"a\\fb\", \"a\\nb\"@en, \"a\\tb\", \"a\\u2028b\", \"\", :b, [] ."
        ))
        .len()
    };
    assert_eq!(violations("true"), 5);
    assert_eq!(violations("false"), 0);
}

#[test]
fn some_value_ignores_a_failure_if_another_value_conforms() {
    let validate = |values: &str| {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:someValue :T ] .
             :T a sh:NodeShape ; sh:class :C ;
                sh:sparql [ sh:select \"SELECT $this ?failure {{ $this <http://example.org/q> ?o BIND(true AS ?failure) }}\" ] .
             :a :p {values} .
             :good a :C . :fails1 a :C ; :q 1 . :fails2 :q 1 ."
        );
        try_reports(&graph, &ShaclConfig::default()).map(|report| report.map(|report| summaries(report.results())))
    };
    for report in validate(":fails1, :good, :bad, :fails2") {
        assert!(report.unwrap().is_empty());
    }
    for report in validate(":fails1, :bad, :fails2") {
        assert!(report.is_err());
    }
    for report in validate(":bad") {
        assert_eq!(report.unwrap(), ["a SomeValue Violation"]);
    }
}

#[test]
fn a_root_class_is_the_top_of_a_class_hierarchy() {
    let violations = |classes: &str| {
        results(&format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:rootClass {classes} ] .
             :a :p :C, :D, :D1, :D2, :E, \"C\" .
             :D1 rdfs:subClassOf :D . :D2 rdfs:subClassOf :X, :D1 . :X rdfs:subClassOf :X ."
        ))
    };
    assert_eq!(
        violations("( :C :D )"),
        ["a RootClass \"C\" Violation", "a RootClass E Violation"]
    );
    assert_eq!(violations(":D").len(), 3);
    assert_eq!(violations(":D, ( :C :E )").len(), 3 + 4);
    let graph = ":S a sh:NodeShape ; sh:targetSubjectsOf rdfs:subClassOf ; sh:rootClass :C . [] rdfs:subClassOf :C .";
    assert_eq!(results(graph).len(), 1);
}

#[test]
fn unique_values_are_the_same_terms_for_all_the_properties() {
    let graph = ":S a sh:NodeShape ; sh:targetClass :C ; sh:targetNode :c ; sh:uniqueValuesFor ( :p :q ) .
         :a a :C ; :p 1, 2 ; :q \"x\" .
         :b a :C ; :p 2, 1 ; :q \"x\" .
         :c a :C ; :p 2, 1 .
         :d a :C ; :p 2, 1.0 ; :q \"x\" .
         :e a :C ; :p 1, 2, 3 ; :q \"x\" .
         :f :p 1, 2 ; :q \"x\" .
         :g a :C . :h a :C .";
    assert_eq!(
        results(graph),
        ["a UniqueValuesFor Violation", "b UniqueValuesFor Violation"]
    );
    // The value nodes are other nodes than the targets here
    let graph = ":S a sh:PropertyShape ; sh:targetNode :a, 1 ; sh:path :r ; sh:uniqueValuesFor :p .
         :a :p 1 ; :r :a, :b, :c, 1 . :b :p 1 . :c :p 2 .";
    assert_eq!(results(graph), ["a UniqueValuesFor Violation"]);
}

#[test]
fn a_malformed_value_of_a_new_parameter_is_an_error() {
    for constraint in [
        "sh:minListLength 1, 2",
        "sh:maxListLength -1",
        "sh:maxListLength \"1\"",
        "sh:uniqueMembers 1",
        "sh:uniqueMembers true, false",
        "sh:singleLine \"true\"",
        "sh:rootClass \"C\"",
        "sh:rootClass ( :C [] )",
        "sh:uniqueValuesFor ( :p 1 )",
    ] {
        assert!(refused(constraint), "{constraint}");
    }
    assert!(!refused("sh:minListLength 1 ; sh:rootClass :C, ( :D :E )"));
}
