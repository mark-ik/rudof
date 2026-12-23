//! What SHACL 1.2 changes or adds, where the W3C suite has no test for it.

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::types::Severity;
use crate::validator::processor::{DataValidation, ShaclProcessor};
use crate::validator::report::ValidationReport;
use crate::validator::{ShaclConfig, ShaclEdition, ShaclValidationMode};
use rudof_iri::IriS;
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
