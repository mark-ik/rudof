//! An engine that is told whether nodes conform to the shapes that others refer to.

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::validator::engine::{Engine, NativeEngine, Retention, Validate};
use crate::validator::nodes::FocusNodes;
use oxrdf::{NamedNode, Term};
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};

/// The results of validating `:a` against `:S`, each with its focus node, component and value, and what the engine
/// asked for.
fn validate(shapes: &str, known: impl Fn(&str, &str) -> Option<bool> + Sync) -> (Vec<String>, Vec<String>) {
    let graph = format!(
        "prefix sh: <http://www.w3.org/ns/shacl#> prefix : <http://example.org/>
         :a :knows :b, :c . :b :knows :d . {shapes}"
    );
    let rdf = OxigraphInMemory::from_str(&graph, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap();
    let schema: IRSchema = ShaclParser::new(rdf.clone()).parse().unwrap().try_into().unwrap();
    let local = |text: String| text.rsplit(['/', '#']).next().unwrap().trim_end_matches('>').to_owned();
    let name = |node: &Object| local(node.to_string());
    let shape_of = |idx| {
        let shape = schema
            .iter()
            .find(|(_, shape)| schema.get_idx(shape.id()) == Some(&idx));
        name(shape.unwrap().1.id())
    };
    let mut asked = Vec::new();
    let mut engine = NativeEngine::default().with_verdicts(|node, idx| {
        let (node, shape) = (name(node), shape_of(idx));
        asked.push(format!("{node} {shape}"));
        known(&node, &shape)
    });
    let runner: &mut dyn Engine<OxigraphInMemory> = &mut engine;
    runner.set_retention(Retention {
        max_results: None,
        store_evidences: false,
    });
    let shape = schema
        .iter()
        .map(|(_, shape)| shape)
        .find(|shape| name(shape.id()) == "S")
        .unwrap();
    let nodes = FocusNodes::single(Term::from(NamedNode::new_unchecked("http://example.org/a")));
    let outcome = shape.validate(&rdf, runner, Some(&nodes), None, &schema).unwrap();
    let results = outcome.violations().iter().map(|it| {
        let component = name(it.constraint_component());
        let value = it.value().map(name).unwrap_or_default();
        format!(
            "{} {} {value}",
            name(it.focus_node()),
            component.trim_end_matches("ConstraintComponent")
        )
    });
    let mut results: Vec<_> = results.collect();
    results.sort();
    drop(engine);
    asked.sort();
    (results, asked)
}

const SHAPES: &str = "
    :S a sh:NodeShape ; sh:property :P .
    :P sh:path :knows ; sh:node :T ; sh:property :Q .
    :Q sh:path :knows ; sh:maxCount 0 .
    :T a sh:NodeShape ; sh:property :R .
    :R sh:path :knows ; sh:minCount 1 ; sh:node :T .";

#[test]
fn a_verdict_takes_the_place_of_the_validation_of_a_nested_shape() {
    // :b knows someone and :c does not. The engine is told that it is the other way round.
    let (results, asked) = validate(SHAPES, |node, _| Some(node == "c"));
    assert_eq!(results, ["a Node b", "b MaxCount "]);
    // Neither :a, which is the target, nor its property shapes, whose results are in the report
    assert_eq!(asked, ["b T", "c T"]);
}

#[test]
fn a_node_without_a_verdict_is_validated() {
    let (results, asked) = validate(SHAPES, |node, _| (node == "d").then_some(true));
    assert_eq!(results, ["a Node c", "b MaxCount "]);
    assert_eq!(asked, ["b R", "b T", "c R", "c T", "d T"]);
}

#[test]
fn every_rule_that_only_asks_whether_a_node_conforms_takes_a_verdict() {
    for (rule, results) in [
        ("sh:not :T", vec!["a Not c"]),
        ("sh:and ( :T )", vec!["a And b"]),
        ("sh:or ( :T )", vec!["a Or b"]),
        ("sh:xone ( :T )", vec!["a Xone b"]),
        ("sh:someValue :T ; sh:maxCount 2", vec![]),
        (
            "sh:qualifiedValueShape :T ; sh:qualifiedMinCount 2",
            vec!["a QualifiedMinCount "],
        ),
        ("sh:qualifiedValueShape :T ; sh:qualifiedMaxCount 1", vec![]),
    ] {
        let shapes =
            format!(":S a sh:PropertyShape ; sh:path :knows ; {rule} . :T a sh:NodeShape ; sh:nodeKind sh:Literal .");
        let (found, asked) = validate(&shapes, |node, _| Some(node == "c"));
        assert_eq!(found, results, "{rule}");
        assert!(asked.iter().all(|it| it == "b T" || it == "c T"), "{rule}: {asked:?}");
    }
}
