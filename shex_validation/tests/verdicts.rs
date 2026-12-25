//! A caller that knows whether some nodes conform can say so, and only the other nodes are checked.

use either::Either;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ShapeLabelIdx, ir::ast2ir::AST2IR};
use shex_validation::{Engine, ValidationResult, ValidatorConfig, ValidatorError};

struct Loaded {
    schema: SchemaIR,
    graph: OxigraphInMemory,
}

impl Loaded {
    fn new(schema: &str, data: &str) -> Self {
        let base = IriS::new_unchecked("http://a.example/");
        let ast = ShExParser::parse(schema, Some(base.clone()), &base).expect("parse schema");
        let mut schema = SchemaIR::new(SemanticActionsRegistry::default());
        AST2IR::new(&ResolveMethod::default(), MapState::default())
            .compile(
                &ast,
                &base,
                &Some(base.clone()),
                &mut schema,
                ValidatorConfig::default().external_resolvers(),
            )
            .expect("compile to IR");
        let graph = OxigraphInMemory::from_str(data, &RDFFormat::Turtle, Some(base.as_str()), &ReaderMode::Strict)
            .expect("parse graph");
        Self { schema, graph }
    }

    fn shape(&self, name: &str) -> ShapeLabelIdx {
        let label = ShapeLabel::iri(IriS::new_unchecked(&format!("http://a.example/{name}")));
        self.schema.get_shape_label_idx(&label).expect("shape")
    }

    /// The result for `<x>` and `<S>`, and how many pairs were checked for it.
    fn check(&self, config: &ValidatorConfig) -> (ValidationResult, usize) {
        let mut engine = Engine::new(config);
        let result = engine.check(&node("x"), &self.shape("S"), &self.schema, &self.graph);
        (result.expect("result"), engine.steps())
    }
}

fn node(name: &str) -> Node {
    Node::parse(&format!("http://a.example/{name}"), None).expect("node")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `<x>` conforms to `<S>` if this is what is known of its value `<y>`, for all shapes.
    fn with(schema: &str, data: &str, conforms: bool) -> bool {
        let known = move |it: &Node, _: &ShapeLabelIdx| (*it == node("y")).then_some(conforms);
        let config = ValidatorConfig::default().with_verdicts(known);
        Loaded::new(schema, data).check(&config).0.is_right()
    }

    #[test]
    fn a_long_chain_is_not_walked() {
        let schema = "<S> { <p> @<S>* ; <q> . }";
        let links: String = (0..500)
            .map(|at| format!("<{at}> <p> <{}> ; <q> 1 .\n", at + 1))
            .collect();
        // The last one has no `<q>`
        let loaded = Loaded::new(schema, &format!("<x> <p> <0> ; <q> 1 . {links}"));
        let (alone, steps) = loaded.check(&ValidatorConfig::default());
        assert!(alone.is_left());
        assert!(steps > 500, "{steps}");

        let shape = loaded.shape("S");
        let known = move |it: &Node, idx: &ShapeLabelIdx| (*it != node("x") && *idx == shape).then_some(false);
        let (result, steps) = loaded.check(&ValidatorConfig::default().with_verdicts(known));
        assert_eq!(steps, 1);
        let Either::Left(errors) = result else {
            panic!("it does not conform")
        };
        let [ValidatorError::ShapeFailed { errors, .. }] = &errors[..] else {
            panic!("{errors:?}")
        };
        let [ValidatorError::FailedPending { failed_pending }] = &errors[..] else {
            panic!("{errors:?}")
        };
        let [(value, idx, _, reasons)] = &failed_pending[..] else {
            panic!("{failed_pending:?}")
        };
        assert_eq!((value, *idx), (&node("0"), shape));
        assert!(reasons.is_empty());
        assert!(errors[0].to_string().contains("http://a.example/0"), "{}", errors[0]);
    }

    #[test]
    fn a_verdict_is_believed() {
        for schema in [
            "<S> { <p> @<T> } <T> { <q> [ 1 ] }",
            "<S> { <p> { <q> [ 1 ] } }",
            "<S> { ^<r> @<T> ; <p> . } <T> { <q> [ 1 ] }",
            "<U> { <p> @<T> } <S> EXTENDS @<U> { <s> . ? } <T> { <q> [ 1 ] }",
            "<U> { <p> . } <S> EXTENDS @<U> { ^<r> @<T> } <T> { <q> [ 1 ] }",
        ] {
            // What is known differs from what the data says
            for data in [
                "<x> <p> <y> . <y> <q> 1 ; <r> <x> .",
                "<x> <p> <y> . <y> <q> 2 ; <r> <x> .",
            ] {
                assert!(with(schema, data, true), "{schema}");
                assert!(!with(schema, data, false), "{schema}");
            }
        }
    }

    #[test]
    fn a_negation_and_an_extra_value_go_by_it() {
        let data = "<x> <p> <y> , <z> . <y> <q> 1 . <z> <q> 1 .";
        let schema = "<S> EXTRA <p> { <p> @<T> } <T> { <q> . }";
        // Without `<y>` there is one value, as it should be
        assert!(with(schema, data, false));
        assert!(!with(schema, data, true));
        let schema = "<S> { <p> . {2} } AND NOT { <p> @<T> {2} } <T> { <q> . }";
        assert!(with(schema, data, false));
        assert!(!with(schema, data, true));
    }

    #[test]
    fn what_is_not_known_is_checked() {
        let schema = "<S> { <p> @<T>* } <T> { <q> [ 1 ] }";
        for (value, conforms) in [("1", true), ("2", false)] {
            let data = format!("<x> <p> <y> , <z> . <z> <q> {value} .");
            assert_eq!(with(schema, &data, true), conforms);
        }
        let nothing = ValidatorConfig::default().with_verdicts(|_, _| None);
        let loaded = Loaded::new(schema, "<x> <p> <y> . <y> <q> 1 .");
        assert!(loaded.check(&nothing).0.is_right());
        assert_eq!(loaded.check(&nothing).1, loaded.check(&ValidatorConfig::default()).1);
    }
}
