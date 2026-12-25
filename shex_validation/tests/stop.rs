//! A caller can stop a check, also one that tries many ways to divide the values of a node, and can check one pair of
//! node and shape without a report as text.

use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ShapeLabelIdx, ir::ast2ir::AST2IR};
use shex_validation::{Engine, ValidatorConfig, ValidatorError};

struct Loaded {
    schema: SchemaIR,
    graph: OxigraphInMemory,
    node: Node,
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
        let node = Node::parse("http://a.example/x", None).expect("parse focus");
        Self { schema, graph, node }
    }

    /// Whether `<x>` conforms to `<S>`.
    fn check(&self, engine: &mut Engine) -> Result<bool, ValidatorError> {
        let result = engine.check(&self.node, &self.shape("S"), &self.schema, &self.graph)?;
        Ok(result.is_right())
    }

    fn shape(&self, name: &str) -> ShapeLabelIdx {
        let label = ShapeLabel::iri(IriS::new_unchecked(&format!("http://a.example/{name}")));
        self.schema.get_shape_label_idx(&label).expect("shape")
    }
}

/// `<x>` with the numbers below `end` as values of `<p>`.
fn values(end: usize) -> String {
    (0..end).map(|at| format!("<x> <p> {at} .\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// The outcome if the check has to end after it asked that many times.
    fn stopped_after(questions: usize, loaded: &Loaded) -> (Result<bool, ValidatorError>, usize) {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let config = ValidatorConfig::default().with_stop(move || count.fetch_add(1, Relaxed) >= questions);
        let result = loaded.check(&mut Engine::new(&config));
        (result, asked.load(Relaxed))
    }

    #[test]
    fn a_check_says_whether_a_node_conforms() {
        let loaded = Loaded::new("<S> { <p> [ 0 1 ] {2} }", &values(2));
        let mut engine = Engine::new(&ValidatorConfig::default());
        assert!(loaded.check(&mut engine).unwrap());
        let loaded = Loaded::new("<S> { <p> [ 0 1 ] {2} }", &values(3));
        assert!(!loaded.check(&mut Engine::new(&ValidatorConfig::default())).unwrap());
    }

    #[test]
    fn a_search_through_many_numbers_ends() {
        // 901 values as so many times 2, 3 and 5 of them
        let loaded = Loaded::new("<S> { ( <p> . {2} ; <p> . {3} ; <p> . {5} )* }", &values(901));
        let (result, asked) = stopped_after(1_500, &loaded);
        assert!(matches!(result, Err(ValidatorError::Cancelled { .. })));
        assert!(asked < 1_510, "{asked}");
    }

    #[test]
    fn a_search_through_many_divisions_ends() {
        let many = "{ ( <p> . {2} ; <p> . {3} ; <p> . {5} )* }";
        for parent in [
            many.to_owned(),
            format!("{{ <q> . }} OR {many}"),
            format!("{{ <p> . * }} AND {many}"),
        ] {
            let schema = format!("<T> {parent} <S> EXTENDS @<T> {{ <p> [ 0 ] }}");
            let loaded = Loaded::new(&schema, &values(902));
            let (result, asked) = stopped_after(5_000, &loaded);
            assert!(matches!(result, Err(ValidatorError::Cancelled { .. })), "{parent}");
            assert!(asked < 5_010, "{asked}");
        }
    }

    #[test]
    fn a_long_chain_of_extended_shapes_is_checked_with_a_small_stack() {
        let shapes: String = (0..1_000)
            .map(|at| format!("<S{}> EXTENDS @<S{at}> {{ }}\n", at + 1))
            .collect();
        let work = move || {
            let start = "<S0> { <p> . }";
            let loaded = Loaded::new(&format!("{start} {shapes} <S> EXTENDS @<S1000> {{ }}"), &values(1));
            assert!(loaded.check(&mut Engine::new(&ValidatorConfig::default())).unwrap());
            let loaded = Loaded::new(&format!("{start} {shapes} <S> EXTENDS @<S1000> {{ }}"), "");
            assert!(!loaded.check(&mut Engine::new(&ValidatorConfig::default())).unwrap());
        };
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        thread.spawn(work).unwrap().join().unwrap();
    }
}
