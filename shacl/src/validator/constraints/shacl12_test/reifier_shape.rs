use super::{parse, refused, reports, results, summaries, summary};
use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::validator::ShaclConfig;
use crate::validator::report::ValidationResult;

const SHAPES: &str = ":S a sh:PropertyShape ; sh:targetSubjectsOf :p ; sh:path :p ; sh:reifierShape :Sourced, :Named .
     :Sourced a sh:NodeShape ; sh:property [ sh:path :source ; sh:minCount 1 ] .
     :Named a sh:NodeShape ; sh:nodeKind sh:IRI .";

#[test]
fn each_reifier_has_to_conform_to_each_shape() {
    let graph = format!(
        "{SHAPES}
         :a :p 1 ~ :r1 {{| :source :s |}} ~ :r2, 2, 3 ~ :r3 .
         _:b :p _:c ~ :r4 , <<( _:c :q 4 )>> ~ _:r5 ."
    );
    let mut violations = results(&graph);
    // The label of a blank node is not the same in each run
    violations.retain(|violation| violation.starts_with("a "));
    assert_eq!(violations, ["a ReifierShape 1 Violation", "a ReifierShape 3 Violation"]);
    for report in reports(&graph, &ShaclConfig::default()) {
        assert_eq!(report.results().len(), 2 + 3);
        let about_1 = |result: &&ValidationResult| summary(result) == violations[0];
        let result = report.results().iter().find(about_1).unwrap();
        assert_eq!(summaries(result.details()), ["r2 MinCount Violation"]);
    }
}

#[test]
fn a_value_node_without_a_reifier_fails_once_for_each_shape_that_requires_one() {
    let graph = format!("{SHAPES} :S sh:reificationRequired true . :a :p 1 ~ :r1 {{| :source :s |}}, 2 .");
    assert_eq!(results(&graph), ["a ReifierShape 2 Violation"; 2]);
    let graph = format!("{SHAPES} :S sh:reificationRequired false . :a :p 1 .");
    assert!(results(&graph).is_empty());
    // Without a shape there is no constraint
    let graph = ":S a sh:PropertyShape ; sh:targetNode :a ; sh:path :p ; sh:reificationRequired true . :a :p 1 .";
    assert!(results(graph).is_empty());
}

#[test]
fn a_reifier_of_either_parameter_declares_for_the_constraint() {
    let graph = ":S a sh:PropertyShape ; sh:targetNode :a ; sh:path :p ;
             sh:reifierShape :R {| sh:message \"own text\" |} ;
             sh:reificationRequired true {| sh:severity sh:Info |} .
         :R a sh:NodeShape .
         :a :p 1 .";
    assert_eq!(results(graph), ["a ReifierShape 1 Info \"own text\""]);
}

#[test]
fn a_reifier_shape_needs_a_path_that_is_an_iri() {
    let compiled = |path: &str| {
        let graph = parse(&format!(
            ":S a sh:PropertyShape ; sh:path {path} ; sh:reifierShape :R . :R a sh:NodeShape ."
        ));
        IRSchema::try_from(ShaclParser::new(graph).parse().unwrap())
    };
    assert!(compiled(":p").is_ok());
    assert!(compiled("[ sh:inversePath :p ]").is_err());
    assert!(compiled("( :p :q )").is_err());
    assert!(refused(
        "sh:property [ sh:path :p ; sh:reifierShape :R ; sh:reificationRequired 1 ]"
    ));
    assert!(refused(
        "sh:property [ sh:path :p ; sh:reifierShape :R ; sh:reificationRequired true, false ]"
    ));
}
