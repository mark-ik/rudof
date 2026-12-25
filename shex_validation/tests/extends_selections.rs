//! End-to-end tests for shapes that extend others: split-constraint validation, also with an extended `ShapeOr`,
//! diamond deduplication, and what counts as a shape below another.
//!
//! In the first ones some parent resolves to several alternatives. They pin the split-constraint semantics: a
//! RESTRICTS-style conjunct is validated against the triples the partition allocated to the buckets in its scope, not
//! against the whole neighbourhood (its CLOSED would reject siblings' triples) and not as a competing partition bucket
//! (it would starve the main constraints).

use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ast::Schema;
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ir::ast2ir::AST2IR};
use shex_validation::{Validator, ValidatorConfig};

fn compile(schema_src: &str, config: &ValidatorConfig) -> SchemaIR {
    let base = IriS::new_unchecked("http://a.example/");
    let ast = if schema_src.starts_with('{') {
        Schema::from_json_str(schema_src).expect("read schema")
    } else {
        ShExParser::parse(schema_src, Some(base.clone()), &base).expect("parse schema")
    };
    let mut map_state = MapState::default();
    let registry = SemanticActionsRegistry::default();
    registry.set_map_state(&mut map_state);
    let mut compiler = AST2IR::new(&ResolveMethod::default(), map_state);
    let mut compiled = SchemaIR::new(registry);
    compiler
        .compile(
            &ast,
            &base,
            &Some(base.clone()),
            &mut compiled,
            config.external_resolvers(),
        )
        .expect("compile to IR");
    compiled
}

fn conforms(schema: &str, data: &str, shape: &str) -> bool {
    let config = ValidatorConfig::default();
    let compiled = compile(schema, &config);
    let mut validator = Validator::new(&compiled, &config).expect("validator");
    let graph = OxigraphInMemory::from_str(data, &RDFFormat::Turtle, None, &ReaderMode::Strict).expect("parse graph");
    let node = Node::parse("http://a.example/s", None).expect("parse focus");
    let shape_label = ShapeLabel::iri(IriS::new_unchecked(shape));
    let result = validator
        .validate_node_shape(&node, &shape_label, &graph, &compiled, &Some(graph.prefixmap().clone()))
        .expect("validate");
    result.get_info(&node, &shape_label).expect("status").is_conformant()
}

/// <Par> is a ShapeOr, forcing the selections path.  <Mid>'s RESTRICTS-style conjunct
/// @<MidC> is CLOSED over the values <Base> accepts: it conforms only when validated
/// against <Mid>'s split (the triples allocated to <Mid> and <Base>), never against the
/// whole neighbourhood, which also holds the <Par>-branch and <Bottom> triples.
const SPLIT_SCHEMA: &str = r#"
BASE <http://a.example/>
<Or1>  CLOSED { <p> ["a"] }
<Or2>  CLOSED { <p> ["b"] }
<Par>  @<Or1> OR @<Or2>
<Base> CLOSED { <p> ["g1" "g2"] }
<MidC> CLOSED { <p> ["g1" "g2"] }
<Mid>  EXTENDS @<Base> CLOSED { } AND @<MidC>
<Bottom> EXTENDS @<Par> EXTENDS @<Mid> CLOSED { <p> ["z"] }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_constraint_sees_only_its_scope() {
        // "a" goes to the <Or1> branch, "g1" to <Base>, "z" to <Bottom>'s own bucket.
        // <MidC> (CLOSED { <p> ["g1" "g2"] }) sees only {"g1"} — over the whole
        // neighbourhood its CLOSED would reject "a" and "z".
        let data = r#"<http://a.example/s> <http://a.example/p> "a", "g1", "z" ."#;
        assert!(conforms(SPLIT_SCHEMA, data, "http://a.example/Bottom"));
    }

    #[test]
    fn split_constraint_other_or_branch() {
        let data = r#"<http://a.example/s> <http://a.example/p> "b", "g2", "z" ."#;
        assert!(conforms(SPLIT_SCHEMA, data, "http://a.example/Bottom"));
    }

    #[test]
    fn missing_base_triple_fails() {
        let data = r#"<http://a.example/s> <http://a.example/p> "a", "z" ."#;
        assert!(!conforms(SPLIT_SCHEMA, data, "http://a.example/Bottom"));
    }

    #[test]
    fn two_base_triples_fail() {
        // <Base> has cardinality {1,1}: "g1" and "g2" cannot both be allocated.
        let data = r#"<http://a.example/s> <http://a.example/p> "a", "g1", "g2", "z" ."#;
        assert!(!conforms(SPLIT_SCHEMA, data, "http://a.example/Bottom"));
    }

    #[test]
    fn unallocatable_triple_fails() {
        let data = r#"<http://a.example/s> <http://a.example/p> "c", "g1", "z" ."#;
        assert!(!conforms(SPLIT_SCHEMA, data, "http://a.example/Bottom"));
    }

    /// A diamond reached through a ShapeOr parent: <D0> arrives via the selected branch of
    /// <DOr> and via the direct EXTENDS @<Da>; its bucket must appear once per selection.
    const DIAMOND_OR_SCHEMA: &str = r#"
BASE <http://a.example/>
<D0>  CLOSED { <p> ["d1" "d2"] }
<Da>  EXTENDS @<D0> CLOSED { <p> ["da"] }
<Db>  EXTENDS @<D0> CLOSED { <p> ["db"] }
<DOr> @<Da> OR @<Db>
<DBottom> EXTENDS @<DOr> EXTENDS @<Da> CLOSED { <p> ["z"] }
"#;

    #[test]
    fn diamond_through_or_deduplicated() {
        // One <D0> triple satisfies the shared ancestor for both inheritance paths.
        let data = r#"<http://a.example/s> <http://a.example/p> "d1", "da", "z" ."#;
        assert!(conforms(DIAMOND_OR_SCHEMA, data, "http://a.example/DBottom"));
    }

    #[test]
    fn diamond_through_or_rejects_two_ancestor_triples() {
        let data = r#"<http://a.example/s> <http://a.example/p> "d1", "d2", "da", "z" ."#;
        assert!(!conforms(DIAMOND_OR_SCHEMA, data, "http://a.example/DBottom"));
    }

    /// A NOT conjunct is not expressible as triple expressions over a split; it must keep
    /// the whole-neighbourhood check even on the selections path.
    const NOT_SCHEMA: &str = r#"
BASE <http://a.example/>
<NOr1> CLOSED { <p> ["a"] }
<NOr2> CLOSED { <p> ["b"] }
<NPar> @<NOr1> OR @<NOr2>
<NMid> { <q> . } AND NOT { <r> ["bad"] }
<NBottom> EXTENDS @<NPar> EXTENDS @<NMid> { <p> ["z"] }
"#;

    #[test]
    fn not_conjunct_checked_against_whole_node() {
        let ok = r#"<http://a.example/s> <http://a.example/p> "a", "z" ;
                     <http://a.example/q> "x" ."#;
        assert!(conforms(NOT_SCHEMA, ok, "http://a.example/NBottom"));

        let bad = r#"<http://a.example/s> <http://a.example/p> "a", "z" ;
                      <http://a.example/q> "x" ;
                      <http://a.example/r> "bad" ."#;
        assert!(!conforms(NOT_SCHEMA, bad, "http://a.example/NBottom"));
    }

    /// Whether `<s>` with these arcs conforms to `<S>`.
    fn has(schema: &str, arcs: &str) -> bool {
        let data = format!("@base <http://a.example/> . <s> {arcs} .");
        conforms(schema, &data, "http://a.example/S")
    }

    #[test]
    fn a_shape_below_another_counts_with_all_that_its_declaration_says() {
        let schema = "ABSTRACT <S> { <p> . } <B> EXTENDS @<S> { <q> . } AND { <r> . }";
        assert!(!has(schema, "<p> 1 ; <q> 1"));
        assert!(has(schema, "<p> 1 ; <q> 1 ; <r> 1"));
        let schema = "ABSTRACT <S> { <p> . } <B> NOT { <z> . } AND EXTENDS @<S> { <q> . }";
        assert!(has(schema, "<p> 1 ; <q> 1"));
        assert!(!has(schema, "<p> 1 ; <q> 1 ; <z> 1"));
        let schema = "<S> { <p> [ 1 ] } <B> EXTENDS @<S> { <p> [ 2 ] } AND { <r> . }";
        assert!(!has(schema, "<p> 1 , 2"));
        assert!(has(schema, "<p> 1 , 2 ; <r> 1"));
    }

    #[test]
    fn an_abstract_shape_below_another_does_not_count_itself() {
        let schema = "ABSTRACT <S> { <p> . } ABSTRACT <B> EXTENDS @<S> { <q> . }";
        assert!(!has(schema, "<p> 1 ; <q> 1"));
        assert!(!has(&format!("{schema} AND {{ <r> . }}"), "<p> 1 ; <q> 1 ; <r> 1"));
        assert!(has(&format!("{schema} <C> EXTENDS @<B> {{ }}"), "<p> 1 ; <q> 1"));
    }

    #[test]
    fn a_branch_that_extends_another_shape_counts_with_what_is_around_it() {
        let schema = "ABSTRACT <S> { <p> . } <B> ( { <z> . } OR EXTENDS @<S> { <q> . } ) AND { <r> . }";
        assert!(!has(schema, "<p> 1 ; <q> 1"));
        assert!(has(schema, "<p> 1 ; <q> 1 ; <r> 1"));
        assert!(!has(schema, "<p> 1 ; <z> 1 ; <r> 1"));
    }

    #[test]
    fn a_shape_that_extends_an_or_without_members_fails() {
        let schema = |members| {
            format!(
                r#"{{ "type": "Schema", "shapes": [
                    {{ "type": "Shape", "id": "http://a.example/S", "extends": ["http://a.example/T"] }},
                    {{ "type": "ShapeOr", "id": "http://a.example/T", "shapeExprs": [{members}] }}
                ] }}"#
            )
        };
        assert!(has(&schema(r#"{ "type": "Shape" }"#), "<p> 1"));
        assert!(!has(&schema(""), "<p> 1"));
    }

    #[test]
    fn a_circle_through_not_and_extends_is_refused() {
        let config = ValidatorConfig::default();
        let refused = |schema: &str| Validator::new(&compile(schema, &config), &config).is_err();
        assert!(refused("<S> { <p> . } <B> EXTENDS @<S> { } AND NOT @<S>"));
        assert!(refused("<S> { <p> NOT @<B> } <B> EXTENDS @<S> { }"));
        assert!(refused(
            "<S> { <p> . } AND NOT @<T> <T> { <q> @<B> } <B> EXTENDS @<S> { }"
        ));
        assert!(!refused(
            "<S> { <p> . } <B> EXTENDS @<S> { } AND NOT @<T> <T> { <q> . }"
        ));
        assert!(!refused("<S> { <p> @<B> ? } <B> EXTENDS @<S> { }"));
    }

    #[test]
    fn a_closed_shape_has_only_arcs_that_a_triple_constraint_is_about() {
        // EXTRA is about the values that a triple constraint doesn't accept
        assert!(!has("<S> CLOSED EXTRA <q> { <p> . }", "<p> 1 ; <q> 1"));
        assert!(has("<S> CLOSED EXTRA <q> { <p> . ; <q> [ 2 ] ? }", "<p> 1 ; <q> 1"));
        let extended = |shape| format!("<T> {shape} <S> EXTENDS @<T> CLOSED EXTRA <q> {{ }}");
        assert!(!has(&extended("{ <p> . }"), "<p> 1 ; <q> 1"));
        assert!(has(&extended("{ <p> . ; <q> [ 2 ] ? }"), "<p> 1 ; <q> 1"));
    }

    #[test]
    fn a_node_that_fails_a_shape_with_many_others_below_it() {
        // Each step doubles the ways down
        let steps = (0..7).map(|at| {
            let next = at + 1;
            format!(
                "<A{at}> EXTENDS @<S{at}> {{ }} <B{at}> EXTENDS @<S{at}> {{ }}
                 <S{next}> EXTENDS @<A{at}> EXTENDS @<B{at}> {{ }}\n"
            )
        });
        let ladder: String = steps.collect();
        let chain: String = (1..60)
            .map(|at| format!("<C{}> EXTENDS @<C{at}> {{ }}\n", at + 1))
            .collect();
        for schema in [
            format!("<S> {{ <p> . }} <S0> EXTENDS @<S> {{ }} {ladder}"),
            format!("<S> {{ <p> . }} <C1> EXTENDS @<S> {{ }} {chain}"),
        ] {
            assert!(!has(&schema, "<q> 1"));
        }
    }
}
