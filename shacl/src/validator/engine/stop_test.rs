//! A caller can stop a validation and limit its results, also with a single node that has very many values.

use crate::error::ValidationError;
use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::validator::engine::{Engine, NativeEngine, Retention, Validate};
use crate::validator::nodes::FocusNodes;
use oxrdf::{NamedNode, Term};
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const VALUES: usize = 300;

/// Validates `:a` against `:S`, whose `:p`, `:q` and `:r` have [`VALUES`] values each: the numbers from 0, those from
/// 100, and lists of one number. Has to end after it asked `questions` times. Also gives how often it asked.
fn validate(shapes: &str, questions: usize, most: Option<usize>) -> (Result<usize, ValidationError>, usize) {
    let values: String = (0..VALUES)
        .map(|at| format!(":a :p {at} ; :q {} ; :r ( {at} ) .\n", at + 100))
        .collect();
    let graph = format!(
        "prefix sh: <http://www.w3.org/ns/shacl#> prefix shnex: <http://www.w3.org/ns/shacl-node-expr#>
         prefix : <http://example.org/> {values} {shapes}"
    );
    let rdf = OxigraphInMemory::from_str(&graph, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap();
    let schema: IRSchema = ShaclParser::new(rdf.clone()).parse().unwrap().try_into().unwrap();
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let mut engine = NativeEngine::default().with_stop(move || count.fetch_add(1, Relaxed) >= questions);
    let keeps: &mut dyn Engine<OxigraphInMemory> = &mut engine;
    keeps.set_retention(Retention {
        max_results: most,
        store_evidences: false,
    });
    let shape = schema
        .iter()
        .map(|(_, shape)| shape)
        .find(|shape| shape.id().to_string().contains("example.org/S"))
        .unwrap();
    let nodes = FocusNodes::single(Term::from(NamedNode::new_unchecked("http://example.org/a")));
    let outcome = shape.validate(&rdf, &mut engine, Some(&nodes), None, &schema);
    (outcome.map(|it| it.violations().len()), asked.load(Relaxed))
}

/// The rules that go over the values of `:p`, with the number of their results.
const RULES: &[(&str, usize)] = &[
    ("sh:nodeKind sh:IRI", VALUES),
    ("sh:nodeKind sh:Literal", 0),
    ("sh:class :C", VALUES),
    ("sh:in ( 1 2 )", VALUES - 2),
    ("sh:maxInclusive 9", VALUES - 10),
    ("sh:pattern '9'", 243),
    ("sh:disjoint :q", VALUES - 100),
    ("sh:subsetOf :q", 100),
    ("sh:equals :q", 200),
    ("sh:lessThan :q", 20_100),
    ("sh:uniqueLang true", 0),
    ("sh:minListLength 1", VALUES),
    ("sh:uniqueValuesFor ( :p )", 0),
    ("sh:node :T", VALUES),
    ("sh:not :T", 0),
    ("sh:and ( :T )", VALUES),
    ("sh:or ( :T )", VALUES),
    ("sh:xone ( :T )", VALUES),
    ("sh:someValue :T", 1),
    ("sh:property :P", VALUES),
    ("sh:qualifiedValueShape :T ; sh:qualifiedMinCount 1", 1),
    ("sh:expression [ shnex:exists [ shnex:pathValues :none ] ]", VALUES),
    ("sh:nodeByExpression :T", VALUES),
    ("sh:reifierShape :T ; sh:reificationRequired true", VALUES),
];

/// All rules as shapes, with the number of their results.
fn shapes() -> impl Iterator<Item = (String, usize)> {
    let property = |rule: &str| {
        format!(
            ":S a sh:PropertyShape ; sh:path :p ; {rule} . :T a sh:NodeShape ; sh:nodeKind sh:IRI .
             :P a sh:PropertyShape ; sh:path :none ; sh:minCount 1 ."
        )
    };
    let list = ":S a sh:PropertyShape ; sh:path :r ; sh:memberShape [ sh:nodeKind sh:IRI ] .".to_owned();
    let closed = ":S a sh:NodeShape ; sh:closed true .".to_owned();
    let rules = RULES.iter().map(move |(rule, results)| (property(rule), *results));
    rules.chain([(list, VALUES), (closed, 3 * VALUES)])
}

#[test]
fn every_rule_asks_for_each_value() {
    for (shapes, results) in shapes() {
        let (outcome, asked) = validate(&shapes, usize::MAX, None);
        assert_eq!(outcome.unwrap(), results, "{shapes}");
        assert!(asked >= VALUES, "{asked}: {shapes}");
        for questions in [0, 1, VALUES / 2] {
            let (outcome, asked) = validate(&shapes, questions, None);
            assert!(matches!(outcome, Err(ValidationError::Cancelled)), "{shapes}");
            assert_eq!(asked, questions + 1, "{shapes}");
        }
    }
}

#[test]
fn every_rule_ends_with_too_many_results() {
    for (shapes, results) in shapes().filter(|(_, results)| *results > 20) {
        let (outcome, asked) = validate(&shapes, usize::MAX, Some(20));
        assert!(
            matches!(outcome, Err(ValidationError::TooManyResults(_, 20))),
            "{shapes}"
        );
        // `sh:lessThan` asks for each pair of values, and some values have no result in any
        assert!(asked < VALUES.max(results / 2), "{asked}: {shapes}");
    }
}
