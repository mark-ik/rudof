//! The prefixes that a shapes graph declares for its SPARQL queries.

use super::functions::rewritten;
use super::{PREFIXES, conforms, parse, try_reports};
use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::validator::ShaclConfig;

const DATA: &str = "prefix owl: <http://www.w3.org/2002/07/owl#> :a :p :bad .";

/// The kinds of queries, each about `:a` and with `prefixes` at the node that holds it. They use the
/// prefix `ex` to find that `:a` does not conform.
fn queries(prefixes: &str) -> [String; 4] {
    [
        "sh:sparql [ PREFIXES sh:select 'SELECT $this WHERE { $this ex:p ex:bad }' ] .",
        ":not :bad .
         :C a sh:ConstraintComponent ; sh:parameter [ sh:path :not ] ; sh:validator :V .
         :V a sh:SPARQLAskValidator ; PREFIXES sh:ask 'ASK { FILTER NOT EXISTS { $this ex:p $not } }' .",
        "sh:expression [
            PREFIXES sh:select 'SELECT ?ok WHERE { BIND (NOT EXISTS { $this ex:p ex:bad } AS ?ok) }'
         ] .",
        "sh:expression [ PREFIXES sh:sparqlExpr 'NOT EXISTS { $this ex:p ex:bad }' ] .",
    ]
    .map(|constraint| {
        let constraint = constraint.replace("PREFIXES", prefixes);
        format!("{DATA} :S a sh:NodeShape ; sh:targetNode :a ; {constraint}")
    })
}

fn declare(prefix: &str, namespace: &str) -> String {
    format!("sh:declare [ sh:prefix '{prefix}' ; sh:namespace '{namespace}'^^xsd:anyURI ]")
}

#[test]
fn queries_use_the_prefixes_that_they_name_or_those_of_the_shapes_graph() {
    let ex = declare("ex", "http://example.org/");
    let ambiguous = format!("{} ; {}", declare("unused", "urn:a:"), declare("unused", "urn:b:"));
    for (prefixes, graph) in [
        ("sh:prefixes :g ;", format!(":g {ex} .")),
        ("sh:prefixes :v ;", format!(":g owl:versionIRI :v ; {ex} .")),
        (
            "sh:prefixes :first ;",
            format!(":first owl:imports :v, 'text' . :g owl:versionIRI :v ; owl:imports :first ; {ex} ."),
        ),
        ("", format!(":g a owl:Ontology ; {ex} .")),
        ("", format!(":g a sh:DataGraph ; {ex} .")),
        ("", format!(":g a sh:RulesGraph ; {ex} .")),
        (
            "",
            format!(":Shapes rdfs:subClassOf sh:ShapesGraph . :g a :Shapes ; {ex} ."),
        ),
        // Declarations that no query reaches, and an ambiguous prefix that no query uses
        (
            "",
            format!(
                ":g a owl:Ontology ; {ex} . :other sh:declare [] ; {} .",
                declare("ex", "urn:a:")
            ),
        ),
        ("", format!(":g a owl:Ontology ; {ex} ; {ambiguous} .")),
    ] {
        for query in queries(prefixes) {
            let graph = format!("{query} {graph}");
            assert!(!conforms(&graph, &ShaclConfig::default()), "{graph}");
            let turtle = format!("{}\n{PREFIXES}{DATA}", rewritten(&graph));
            assert!(!conforms(&turtle, &ShaclConfig::default()), "{turtle}");
        }
    }
}

#[test]
fn malformed_and_ambiguous_prefixes_are_errors() {
    let refused = |graph: &str| {
        let schema = ShaclParser::new(parse(graph)).parse().map(IRSchema::try_from);
        !matches!(schema, Ok(Ok(_))) || try_reports(graph, &ShaclConfig::default()).iter().all(Result::is_err)
    };
    let ambiguous = format!(
        "{} ; {}",
        declare("ex", "http://example.org/"),
        declare("ex", "urn:other:")
    );
    for (prefixes, graph) in [
        ("", ""),
        ("sh:prefixes :g ;", ":g a owl:Ontology ."),
        ("sh:prefixes 'http://example.org/' ;", ""),
        ("sh:prefixes :g ;", &format!(":g {ambiguous} .")),
        ("", &format!(":g a owl:Ontology ; {ambiguous} .")),
        ("sh:prefixes :g ;", ":g sh:declare [ sh:prefix 'ex' ] ."),
        (
            "sh:prefixes :g ;",
            ":g sh:declare [ sh:namespace 'http://example.org/' ] .",
        ),
        (
            "sh:prefixes :g ;",
            ":g sh:declare [ sh:prefix 'ex', 'e' ; sh:namespace 'http://example.org/' ] .",
        ),
        (
            "sh:prefixes :g ;",
            ":g sh:declare [ sh:prefix 'ex'@en ; sh:namespace 'http://example.org/' ] .",
        ),
        (
            "sh:prefixes :g ;",
            ":g sh:declare [ sh:prefix 'ex' ; sh:namespace <http://example.org/> ] .",
        ),
        (
            "sh:prefixes :g ;",
            ":g sh:declare [ sh:prefix 'ex' ; sh:namespace 'relative' ] .",
        ),
    ] {
        for query in queries(prefixes) {
            let graph = format!("{query} {graph}");
            assert!(refused(&graph), "{graph}");
        }
    }
}
