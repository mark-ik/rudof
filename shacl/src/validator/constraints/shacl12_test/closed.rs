use super::{local, refused, reports};
use crate::validator::ShaclConfig;
use crate::validator::report::ValidationResult;
use rudof_rdf::rdf_core::term::Object;

/// `focus property value` for each result, sorted, on which all the reports have to agree.
fn disallowed(graph: &str) -> Vec<String> {
    let [native, others @ ..] = reports(graph, &ShaclConfig::default()).map(|report| {
        let line = |result: &ValidationResult| {
            let property = result.path().unwrap().pred().unwrap();
            [
                result.focus_node(),
                &Object::Iri(property.clone()),
                result.value().unwrap(),
            ]
            .map(local)
            .join(" ")
        };
        let mut lines: Vec<_> = report.results().iter().map(line).collect();
        lines.sort();
        lines
    });
    for other in others {
        assert_eq!(native, other, "{graph}");
    }
    native
}

#[test]
fn a_closed_property_shape_looks_at_the_value_nodes() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [
             sh:path :p ; sh:closed true ; sh:ignoredProperties ( :q ) ; sh:property [ sh:path :r ] ] .
         :a :p :b, :c, \"text\", _:d ; :s 1 .
         :b :q 1 ; :r 2 ; :s 3, 4 .
         :c :q 1 .
         _:d :s 5 .";
    assert_eq!(disallowed(graph), ["a s 3", "a s 4", "a s 5"]);
}

#[test]
fn a_shape_closed_by_types_follows_only_declared_classes_and_node_shapes() {
    let violations = |shapes: &str| {
        disallowed(&format!(
            "{shapes}
             :S a sh:NodeShape ; sh:targetNode :a ; sh:closed sh:ByTypes ; sh:ignoredProperties ( :ignored ) .
             :A rdfs:subClassOf :A1 . :A1 rdfs:subClassOf :A2 ; sh:property [ sh:path :of_A1 ] .
             :A2 rdfs:subClassOf :A ; sh:property [ sh:path :of_A2 ], [ sh:path ( :sequence :of_A2 ) ] .
             :T sh:targetClass :A2 ; sh:property [ sh:path :of_T ] ; sh:node :U .
             :U sh:property [ sh:path :of_U ] .
             :B sh:property [ sh:path :of_B ] .
             :a a :A, :B, :C ; :ignored 1 ; :of_A1 1 ; :of_A2 1 ; :of_T 1 ; :of_U 1 ; :of_B 1 ; :sequence 1 ."
        ))
    };
    assert_eq!(
        violations(""),
        ["a of_A1 1", "a of_A2 1", "a of_T 1", "a of_U 1", "a sequence 1"]
    );
    assert_eq!(
        violations(":A a rdfs:Class ."),
        ["a of_A2 1", "a of_T 1", "a of_U 1", "a sequence 1"]
    );
    let classes = ":A a rdfs:Class . :A1 a :Metaclass . :Metaclass rdfs:subClassOf rdfs:Class . :A2 a sh:ShapeClass .";
    assert_eq!(violations(classes), ["a of_U 1", "a sequence 1"]);
    assert_eq!(violations(&format!("{classes} :T a sh:NodeShape .")), ["a sequence 1"]);
}

#[test]
fn a_shape_can_allow_only_the_ignored_properties_or_none() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:closed sh:ByTypes ; sh:ignoredProperties ( :q ) ;
             sh:property [ sh:path :p ] .
         :a :p 1 ; :q 2 .";
    assert_eq!(disallowed(graph), ["a p 1"]);
    // A shape closed to nothing at all
    assert_eq!(
        disallowed(":S a sh:NodeShape ; sh:targetNode :a ; sh:closed true . :a :p 1 ; :q 2 ."),
        ["a p 1", "a q 2"]
    );
}

#[test]
fn a_malformed_closed_shape_is_an_error() {
    for constraint in [
        "sh:closed \"true\"",
        "sh:closed :ByTypes",
        "sh:closed true, false",
        "sh:closed true ; sh:ignoredProperties ( :p ), ( :q )",
        "sh:closed true ; sh:ignoredProperties ( \"p\" )",
        "sh:closed true ; sh:ignoredProperties :p",
    ] {
        assert!(refused(constraint), "{constraint}");
    }
    assert!(!refused("sh:closed false ; sh:ignoredProperties ()"));
    assert!(!refused("sh:closed sh:ByTypes"));
}
