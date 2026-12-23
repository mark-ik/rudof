//! The values that property shapes derive with `sh:values` and `sh:defaultValue`, as node expressions see them.

use super::functions::evaluate;
use super::{conforms, results};
use crate::validator::ShaclConfig;

/// `:name` is derived for the people, `:label` from it, and `:status` has a default value.
const SHAPES: &str = "
    :Person a sh:NodeShape ; sh:targetClass :P ; sh:property :Person-name, :Person-label, :Person-status .
    :Person-name a sh:PropertyShape ; sh:path :name ; sh:values [ shnex:pathValues :givenName ] .
    :Person-label a sh:PropertyShape ; sh:path :label ; sh:values [ shnex:pathValues :name ] .
    :Person-status a sh:PropertyShape ; sh:path :status ; sh:defaultValue :new .
    :a a :P ; :givenName 1 ; :status :old .
    :b a :P ; :givenName 1, 2 ; :name 2, 3 .
    :c :givenName 4 ; :name 5 .
";

/// The sorted output nodes of `expr`.
fn values(expr: &str, graph: &str) -> String {
    let nodes = evaluate(expr, graph, None).unwrap();
    let mut nodes: Vec<_> = nodes.split(' ').collect();
    nodes.sort_unstable();
    nodes.join(" ")
}

#[test]
fn a_path_expression_includes_the_derived_values_of_a_target() {
    for (node, property, expected) in [
        (":a", ":name", "1"),
        (":b", ":name", "1 2 3"),
        // Only the targets of the shape have derived values
        (":c", ":name", "5"),
        (":c", ":label", ""),
        // The values of one derived property are those of another
        (":b", ":label", "1 2 3"),
        // The default value is for a node without any other value
        (":a", ":status", "old"),
        (":b", ":status", "new"),
        (":c", ":status", ""),
        // Only the values of a property are derived, not those of a longer path
        (":b", "( :name )", "2 3"),
        (":b", "[ sh:zeroOrOnePath :name ]", "2 3 b"),
    ] {
        let expr = format!("[ shnex:pathValues {property} ; shnex:focusNode {node} ]");
        assert_eq!(values(&expr, SHAPES), expected, "{expr}");
    }
}

#[test]
fn a_property_shape_derives_values_for_its_own_targets_and_those_of_every_shape_that_has_it() {
    let graph = format!(
        "{SHAPES} :Person-name sh:targetNode :c .
         :Other a sh:NodeShape ; sh:targetSubjectsOf :other ; sh:property :Person-name .
         :Second a sh:PropertyShape ; sh:targetNode :a, :d ; sh:path :name ; sh:values 6 ; sh:defaultValue 7 .
         :Third a sh:PropertyShape ; sh:targetNode :e ; sh:path :name ; sh:defaultValue 8 .
         :d :givenName 1 ; :other :c . :Named a sh:PropertyShape ; sh:path :name ; sh:values 10 . :f sh:shape :Named ."
    );
    for (node, expected) in [(":c", "4 5"), (":a", "1 6"), (":d", "1 6"), (":e", "8"), (":f", "10")] {
        let expr = format!("[ shnex:pathValues :name ; shnex:focusNode {node} ]");
        assert_eq!(values(&expr, &graph), expected, "{expr}");
    }
}

#[test]
fn a_deactivated_property_shape_derives_nothing() {
    let graph =
        format!("{SHAPES} :Person-name sh:deactivated [ shnex:exists [ shnex:pathValues :off ] ] . :a :off 1 .");
    for (node, expected) in [(":a", ""), (":b", "1 2 3")] {
        let expr = format!("[ shnex:pathValues :name ; shnex:focusNode {node} ]");
        assert_eq!(values(&expr, &graph), expected, "{expr}");
    }
}

#[test]
fn constraints_see_derived_values_in_every_engine() {
    let shape = |count: usize| {
        format!(
            "{SHAPES} :S a sh:NodeShape ; sh:targetNode :b ;
                 sh:expression [ shnex:exists [ shnex:nodes [ shnex:pathValues :label ] ; shnex:filterShape [ sh:hasValue 1 ] ] ] ;
                 sh:property [ sh:path :total ; sh:values [ shnex:count [ shnex:pathValues :label ] ] ; sh:hasValue {count} ] ."
        )
    };
    assert!(conforms(&shape(3), &ShaclConfig::default()));
    assert_eq!(results(&shape(4)), ["b HasValue Violation"]);
}

#[test]
fn a_derived_value_that_depends_on_itself_is_a_failure() {
    let property = |values: &str| {
        format!(
            ":S a sh:NodeShape ; sh:targetNode :a ; sh:property [ sh:path :p ; sh:values {values} ] .
             :a :p 1 ; :q :b . :T a sh:PropertyShape ; sh:path :q ; sh:values 1 ."
        )
    };
    let expr = "[ shnex:pathValues :p ; shnex:focusNode :a ]";
    let error = evaluate(expr, &property("[ shnex:pathValues :p ]"), None).unwrap_err();
    assert!(error.contains("levels deep"), "{error}");

    // The targets are read from the values that the shape derives for them
    let graph = property("2") + ":S sh:targetNode [ shnex:pathValues :p ; shnex:focusNode :a ] .";
    let error = evaluate(expr, &graph, None).unwrap_err();
    assert!(error.contains("The targets of"), "{error}");

    let graph = property("[ shnex:instancesOf 1 ]");
    assert!(evaluate(expr, &graph, None).unwrap_err().contains("must be IRIs"));
}
