use super::{conforms, edition, parse, reports, results, try_reports};
use crate::ir::{IRSchema, RecursionSemantics};
use crate::rdf::ShaclParser;
use crate::types::Severity;
use crate::validator::{ShaclConfig, ShaclEdition};
use rudof_rdf::rdf_core::term::Object;

#[test]
fn a_shape_is_ignored_for_the_nodes_that_do_not_meet_all_its_conditions() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b, :c ; sh:condition [ sh:class :C ], :D ;
            sh:nodeKind sh:Literal ; sh:property [ sh:path :p ; sh:minCount 1 ] .
         :D sh:property [ sh:path :q ; sh:minCount 1 ] .
         :a a :C ; :q 1 . :b a :C . :c :q 1 .";
    assert_eq!(results(graph), ["a MinCount Violation", "a NodeKind a Violation"]);
}

#[test]
fn a_node_conforms_to_a_shape_that_is_ignored_for_it() {
    for (constraint, violation) in [
        ("sh:node :T", "a Node a Violation"),
        ("sh:not :T", "b Not b Violation"),
        ("sh:xone ( :T [ sh:nodeKind sh:Literal ] )", "a Xone a Violation"),
        (
            "sh:property [ sh:path :self ; sh:qualifiedValueShape :T ; sh:qualifiedMinCount 1 ]",
            "a QualifiedMinCount Violation",
        ),
    ] {
        let graph = format!(
            ":S a sh:NodeShape ; sh:targetNode :a, :b ; {constraint} .
             :T sh:condition [ sh:class :C ] ; sh:nodeKind sh:Literal .
             :a a :C ; :self :a . :b :self :b ."
        );
        assert_eq!(results(&graph), [violation], "{constraint}");
    }
}

#[test]
fn the_condition_of_a_property_shape_is_about_the_focus_node() {
    let graph =
        ":S a sh:PropertyShape ; sh:targetNode :a, :b ; sh:path :p ; sh:condition [ sh:class :C ] ; sh:class :C .
         :a a :C ; :p :x . :b :p :y .";
    assert_eq!(results(graph), ["a Class x Violation"]);
    // The focus nodes of a nested property shape are the value nodes of the outer one
    let graph = ":S a sh:PropertyShape ; sh:targetNode :a ; sh:path :p ;
            sh:property [ sh:path :q ; sh:condition [ sh:class :C ] ; sh:minCount 1 ] .
         :a :p :x, :y . :x a :C .";
    assert_eq!(results(graph), ["x MinCount Violation"]);
}

#[test]
fn a_condition_that_is_a_shape_and_a_class_brings_the_superclasses_that_are_both() {
    // :Middle is a class only and :Other a shape only
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b ; sh:condition :Sub ; sh:nodeKind sh:Literal .
         :Sub a sh:NodeShape, rdfs:Class ; rdfs:subClassOf :Middle, :Other .
         :Middle a rdfs:Class ; rdfs:subClassOf :Super .
         :Super a sh:ShapeClass ; sh:property [ sh:path :p ; sh:minCount 1 ] .
         :Other a sh:NodeShape ; sh:property [ sh:path :q ; sh:minCount 1 ] .
         :a :p 1 .";
    assert_eq!(results(graph), ["a NodeKind a Violation"]);
    assert_eq!(
        results(&graph.replace(":Sub a sh:NodeShape, rdfs:Class", ":Sub a sh:NodeShape")),
        ["a NodeKind a Violation", "b NodeKind b Violation"]
    );
}

#[test]
fn the_severities_that_keep_a_node_from_conforming_apply_to_conditions() {
    let graph = |severity: &str| {
        format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:condition [ sh:severity {severity} ; sh:class :C ] ;
                sh:nodeKind sh:Literal ."
        )
    };
    // Only a condition that is met lets the constraint of :S fail
    let violations = ShaclConfig::default().with_conformance_disallows(Some(vec![Severity::Violation]));
    assert!(conforms(&graph("sh:Violation"), &violations));
    assert!(!conforms(&graph("sh:Warning"), &violations));
    assert!(conforms(&graph("sh:Warning"), &ShaclConfig::default()));
    assert!(!conforms(&graph("sh:Debug"), &ShaclConfig::default()));
    assert!(conforms(&graph("sh:Debug"), &edition(ShaclEdition::V1_0)));
}

#[test]
fn a_condition_that_cannot_be_checked_is_a_failure_even_if_another_is_not_met() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a ; sh:condition :A, :Fails, :Z ; sh:nodeKind sh:IRI .
         :A sh:nodeKind sh:Literal . :Z sh:nodeKind sh:Literal .
         :Fails sh:sparql [ sh:select \"SELECT $this ?failure { $this ?p ?o BIND(true AS ?failure) }\" ] .
         :a :p 1 .";
    for report in try_reports(graph, &ShaclConfig::default()) {
        assert!(report.is_err());
    }
}

#[test]
fn only_the_nodes_that_meet_the_conditions_are_evidence() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b ; sh:condition [ sh:class :C ] ; sh:nodeKind sh:IRI .
         :a a :C .";
    let [a, s] = ["a", "S"].map(|local| Object::iri(format!("http://example.org/{local}").parse().unwrap()));
    for report in reports(graph, &ShaclConfig::default().with_store_evidences(true)) {
        assert_eq!(report.evidences().len(), 2);
        for evidence in report.evidences() {
            assert_eq!(evidence.focus_node(), &a);
            assert!(evidence.is_shape_level() || evidence.source() == Some(&s));
        }
    }
}

#[test]
fn conditions_do_not_change_the_target_nodes_that_sh_unique_values_for_compares() {
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b ; sh:condition [ sh:class :C ] ; sh:uniqueValuesFor :id .
         :a a :C ; :id 1 . :b :id 1 .";
    assert_eq!(results(graph), ["a UniqueValuesFor Violation"]);
}

#[test]
fn a_condition_that_refers_to_its_shape_is_a_negation_in_a_cycle() {
    let ast = ShaclParser::new(parse(":S a sh:NodeShape ; sh:condition [ sh:node :S ] ."))
        .parse()
        .unwrap();
    for semantics in [
        RecursionSemantics::None,
        RecursionSemantics::Lfp,
        RecursionSemantics::Gfp,
    ] {
        assert!(
            IRSchema::compile_with_recursion(&ast, semantics).is_err(),
            "{semantics}"
        );
    }
}
