use super::{reports, results};
use crate::validator::ShaclConfig;
use crate::validator::report::Evidence;

#[test]
fn the_data_names_the_shapes_of_a_node() {
    let graph = ":S a sh:NodeShape ; sh:class :C .
         :T a sh:PropertyShape ; sh:targetNode :b, :c ; sh:path :p ; sh:minCount 1 .
         :a sh:shape :S, :T, :Unknown . :b sh:shape :T . _:x sh:shape [ a sh:NodeShape ; sh:class :C ] .";
    assert_eq!(
        results(graph),
        [
            "a Class a Violation",
            "a MinCount Violation",
            "b MinCount Violation",
            "c MinCount Violation"
        ]
    );
}

#[test]
fn a_shape_that_only_the_data_names_needs_no_type() {
    assert_eq!(
        results(":S sh:nodeKind sh:Literal . :a sh:shape :S ."),
        ["a NodeKind a Violation"]
    );
}

#[test]
fn a_shape_that_the_data_names_can_be_one_that_others_refer_to() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:node :T .
         :T a sh:NodeShape ; sh:property :P .
         :P a sh:PropertyShape ; sh:path :p ; sh:minCount 1 .
         :b sh:shape :T . :c sh:shape :P .";
    assert_eq!(
        results(graph),
        ["a Node a Violation", "b MinCount Violation", "c MinCount Violation"]
    );
}

#[test]
fn the_nodes_that_name_a_shape_are_its_target_nodes_for_sh_unique_values_for() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:uniqueValuesFor :id .
         :a :id 1 . :b :id 1 ; sh:shape :S . :c :id 1 .";
    assert_eq!(
        results(graph),
        ["a UniqueValuesFor Violation", "b UniqueValuesFor Violation"]
    );
}

#[test]
fn a_node_that_conforms_to_the_shape_it_names_is_evidence() {
    let graph = ":S a sh:NodeShape ; sh:nodeKind sh:IRI . :a sh:shape :S .";
    let config = ShaclConfig::default()
        .with_store_evidences(true)
        .with_evidence_shapes_only(true);
    for report in reports(graph, &config) {
        assert_eq!(report.evidences().len(), 1);
        assert!(report.evidences().iter().all(Evidence::is_shape_level));
    }
}
