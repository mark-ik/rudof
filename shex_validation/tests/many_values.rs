//! Nodes with many values for a predicate of several triple constraints. The ways to give the values to the
//! constraints are too many to go through them one by one.

use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ir::ast2ir::AST2IR};
use shex_validation::{Validator, ValidatorConfig};

const PREFIX: &str = "prefix : <http://a.example/>";

/// Whether `:x` conforms to `:S`.
fn conforms(schema: &str, data: &str) -> bool {
    let base = IriS::new_unchecked("http://a.example/");
    let ast = ShExParser::parse(&format!("{PREFIX}\n{schema}"), None, &base).expect("parse schema");
    let config = ValidatorConfig::default();
    let mut schema = SchemaIR::new(SemanticActionsRegistry::default());
    AST2IR::new(&ResolveMethod::default(), MapState::default())
        .compile(
            &ast,
            &base,
            &Some(base.clone()),
            &mut schema,
            config.external_resolvers(),
        )
        .expect("compile to IR");
    let data = format!("{PREFIX}\n{data}");
    let graph = OxigraphInMemory::from_str(&data, &RDFFormat::Turtle, None, &ReaderMode::Strict).expect("parse graph");
    let node = Node::parse("http://a.example/x", None).expect("parse focus");
    let label = ShapeLabel::iri(IriS::new_unchecked("http://a.example/S"));
    let result = Validator::new(&schema, &config)
        .expect("validator")
        .validate_node_shape(&node, &label, &graph, &schema, &None)
        .expect("validate");
    result.get_info(&node, &label).expect("status").is_conformant()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = ":S { :knows @:Person * ; :knows @:Robot {0,3} } :Person { :is [ 1 ] } :Robot { :is [ 2 ] }";

    /// The first ones are robots, and the last one is what is given.
    fn knows(robots: usize, last: usize) -> String {
        let is = |at| if at < robots { 2 } else { 1 };
        let friends = (0..40).map(|at| format!(":x :knows :f{at} . :f{at} :is {} .\n", is(at)));
        let last = format!(":x :knows :last . :last :is {last} .");
        friends.chain([last]).collect()
    }

    #[test]
    fn references_decide_who_goes_where() {
        assert!(conforms(SCHEMA, &knows(0, 1)));
        assert!(conforms(SCHEMA, &knows(3, 1)));
        assert!(conforms(SCHEMA, &knows(2, 2)));
        assert!(!conforms(SCHEMA, &knows(3, 2)));
        assert!(!conforms(SCHEMA, &knows(3, 3)));
    }

    #[test]
    fn numbers_decide_who_goes_where() {
        let data: String = (0..40).map(|at| format!(":x :p {at} .\n")).collect();
        for (least, most, expected) in [(23, 23, true), (0, 40, true), (0, 22, false), (24, 40, false)] {
            let schema = format!(":S {{ :p . {{17}} ; :p . {{{least},{most}}} }}");
            assert_eq!(conforms(&schema, &data), expected, "{schema}");
        }
    }

    #[test]
    fn a_group_with_a_number_repeats_inside_of_another() {
        let schema = ":S { ( ( :a . | :b . ) {2} ; :c . ) * }";
        assert!(conforms(schema, ":x :a 1 ; :b 1 ; :c 1 ."));
        assert!(conforms(schema, ":x :a 1, 2, 3 ; :b 1 ; :c 1, 2 ."));
        assert!(!conforms(schema, ":x :a 1, 2 ; :b 1 ; :c 1, 2 ."));
    }

    #[test]
    fn a_shape_that_extends_another_takes_its_values() {
        let data: String = (0..1_000).map(|at| format!(":x :p {at} .\n")).collect();
        for (own, theirs, expected) in [
            (":p [ 1 2 3 ] {2}", "{ :p . * }", true),
            (":p . {2}", "{ :p . {998} }", true),
            (":p . {2}", "{ :p . {997} }", false),
            (":p [ 1 2 ] {2} ; :p [ 1 3 ] ; :p [ 2 3 ]", "{ :p . * }", false),
            (":p [ 1 2 3 ] {2}", "{ :p . * } AND { :p . {998} }", true),
            (":p [ 1 2 3 ] {2}", "{ :p . * } AND NOT { :p . {998} }", false),
        ] {
            let schema = format!(":T {theirs} :S EXTENDS @:T {{ {own} }}");
            assert_eq!(conforms(&schema, &data), expected, "{schema}");
        }
    }
}
