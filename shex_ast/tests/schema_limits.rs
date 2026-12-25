//! Schemas that someone else wrote: deep nesting, long lines, long chains, and parts that include themselves. None of
//! them uses up the stack, which has 1 MiB here as in the main thread on Windows, or keeps the reader busy for long.

use rudof_iri::IriS;
use shex_ast::ir::external_resolver::ExternalShapeResolverRegistry;
use shex_ast::ir::semantic_actions_registry::SemanticActionsRegistry;
use shex_ast::ir::{ast2ir::AST2IR, map_state::MapState, schema_ir::SchemaIR};
use shex_ast::{ResolveMethod, ShExParser, ast::Schema};

fn compile(schema: &Schema) -> Result<SchemaIR, String> {
    let base = IriS::new_unchecked("http://a.example/");
    let mut compiled = SchemaIR::new(SemanticActionsRegistry::default());
    AST2IR::new(&ResolveMethod::default(), MapState::default())
        .compile(
            schema,
            &base,
            &Some(base.clone()),
            &mut compiled,
            &ExternalShapeResolverRegistry::default(),
        )
        .map(|()| compiled)
        .map_err(|error| error.to_string())
}

/// Reads and compiles a schema in ShExC with a small stack.
fn load(schema: String) -> Result<SchemaIR, String> {
    small_stack(move || {
        let base = IriS::new_unchecked("http://a.example/");
        let schema = ShExParser::parse(&schema, Some(base.clone()), &base).map_err(|error| error.to_string())?;
        compile(&schema)
    })
}

/// The same for a shape in ShExJ.
fn load_json(shape: String) -> Result<SchemaIR, String> {
    small_stack(move || {
        let schema = format!(
            r#"{{ "@context": "http://www.w3.org/ns/shex.jsonld", "type": "Schema",
                  "shapes": [ {{ "type": "ShapeDecl", "id": "http://a.example/S", "shapeExpr": {shape} }} ] }}"#
        );
        compile(&Schema::from_json_str(&schema).map_err(|error| error.to_string())?)
    })
}

fn small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::Builder::new().stack_size(1 << 20);
    thread.spawn(work).unwrap().join().unwrap()
}

fn nested(levels: usize, open: &str, inner: &str, close: &str) -> String {
    format!("{}{inner}{}", open.repeat(levels), close.repeat(levels))
}

/// One declaration for each number below `end`.
fn each(end: usize, declaration: impl Fn(usize) -> String) -> String {
    (0..end).map(declaration).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(levels: usize) -> [(&'static str, String); 5] {
        [
            ("shapes", format!("<S> {}", nested(levels, "(", "{ <p> . }", ")"))),
            (
                "negations",
                format!("<S> {}", nested(levels, "NOT (", "{ <p> . }", ")")),
            ),
            (
                "groups",
                format!("<S> {{ {} }}", nested(levels - 1, "( ", "<p> .", " )")),
            ),
            (
                "repeated groups",
                format!("<S> {{ {} }}", nested(levels - 1, "( <q> . | ", "<p> .", " )*")),
            ),
            ("inner shapes", format!("<S> {}", nested(levels, "{ <p> ", ".", " }"))),
        ]
    }

    #[test]
    fn up_to_64_levels_are_read_and_compiled() {
        for (kind, schema) in kinds(63) {
            assert!(load(schema).is_ok(), "{kind}");
        }
    }

    #[test]
    fn more_levels_are_refused() {
        for (kind, schema) in kinds(66).into_iter().chain(kinds(5_000)) {
            let error = load(schema).expect_err(kind);
            let first = error.lines().next().unwrap();
            assert!(
                first.ends_with("Parentheses and braces are nested more than 64 levels deep"),
                "{kind}: {error}"
            );
        }
    }

    #[test]
    fn levels_in_shexj() {
        let shape = r#"{ "type": "Shape" }"#;
        for (open, close) in [
            (r#"{ "type": "ShapeNot", "shapeExpr": "#, " }"),
            (r#"{ "type": "ShapeAnd", "shapeExprs": [ { "type": "Shape" }, "#, " ] }"),
            (
                r#"{ "type": "Shape", "expression": { "type": "TripleConstraint", "predicate": "http://a.example/p", "valueExpr": "#,
                " } }",
            ),
        ] {
            assert!(load_json(nested(60, open, shape, close)).is_ok(), "{open}");
            assert!(load_json(nested(5_000, open, shape, close)).is_err(), "{open}");
        }
    }

    #[test]
    fn a_long_line_is_read_once() {
        // Each error that the parser drops on its way went through the whole line
        let schema = load(each(2_000, |at| format!("<S{at}> {{ <p> [ {at} ] }} ")));
        assert_eq!(schema.unwrap().shapes().count(), 2_000);
    }

    #[test]
    fn long_lists_and_chains_compile() {
        for operator in ["AND", "OR"] {
            let list = each(5_000, |at| format!("{operator} {{ <p{at}> . }}\n"));
            assert!(load(format!("<S> {{ }} {list}")).is_ok(), "{operator}");
        }
        let chain = each(20_000, |at| format!("<S{at}> @<S{}>\n", at + 1));
        assert!(load(format!("{chain} <S20000> {{ }}")).is_ok());
    }

    #[test]
    fn a_negated_reference_counts_next_to_a_plain_one() {
        let has_circle = |schema: &str| load(schema.to_owned()).unwrap().has_neg_cycle();
        assert!(has_circle("<S> { <p> @<T> } <T> NOT @<S>"));
        assert!(has_circle("<S> { <p> @<T> } <T> @<S> AND NOT @<S>"));
        assert!(!has_circle("<S> { <p> @<T> } <T> @<S> AND @<S>"));
        assert!(!has_circle("<S> { <p> @<T> } <T> @<S> AND NOT @<U> <U> { }"));
    }

    #[test]
    fn a_shape_can_extend_others_in_1024_ways() {
        let refused = |schema: String, shape: &str| {
            let error = load(schema).expect_err(shape);
            assert_eq!(
                error,
                format!("The shape {shape} extends others in more than 1024 ways")
            );
        };
        let chain = |end| {
            let shapes = each(end, |at| format!("<S{}> EXTENDS @<S{at}> {{ }}\n", at + 1));
            format!("<S0> {{ }} {shapes}")
        };
        assert!(load(chain(1_000)).is_ok());
        refused(chain(5_000), "<http://a.example/S1024>");

        // Each step doubles the ways up
        let diamonds = |end| {
            let shapes = each(end, |at| {
                let next = at + 1;
                format!(
                    "<A{at}> EXTENDS @<S{at}> {{ }} <B{at}> EXTENDS @<S{at}> {{ }}
                     <S{next}> EXTENDS @<A{at}> EXTENDS @<B{at}> {{ }}\n"
                )
            });
            format!("<S0> {{ }} {shapes}")
        };
        assert!(load(diamonds(8)).is_ok());
        assert!(load(diamonds(60)).is_err());

        // Each step doubles the choices
        let choices = |end| {
            let shapes = each(end, |at| {
                format!(
                    "<S{}> EXTENDS @<C{at}> {{ }} <C{at}> @<S{at}> OR {{ <p{at}> . }}\n",
                    at + 1
                )
            });
            let both = each(end, |at| format!("EXTENDS @<C{at}> "));
            format!("<S0> {{ }} {shapes} <S> {both} {{ }}")
        };
        assert!(load(choices(3)).is_ok());
        assert!(load(choices(60)).is_err());
    }

    #[test]
    fn a_reference_back_to_the_shape_can_be_extended() {
        assert!(load("<A> @<A> AND { <p> . } <B> EXTENDS @<A> { }".to_owned()).is_ok());
        // An AND is extended through its first operand with a shape, an OR through each of its operands
        for (operator, is_ok) in [("AND", true), ("OR", false)] {
            let all = each(20, |to| format!("@<A{to}> {operator} "));
            let shapes = each(20, |at| format!("<A{at}> {all} {{ }}\n"));
            assert_eq!(
                load(format!("{shapes} <B> EXTENDS @<A0> {{ }}")).is_ok(),
                is_ok,
                "{operator}"
            );
        }
    }

    #[test]
    fn choices_after_the_main_shape_are_not_ways_to_extend_it() {
        let choices = each(2_000, |at| format!("{{ <p> [ {at} ] }} OR "));
        let schema = format!("<A> {{ <p> . }} AND ( {choices} {{ }} ) <B> EXTENDS @<A> {{ }}");
        assert!(load(schema).is_ok());
    }

    #[test]
    fn a_part_can_include_itself_in_an_inner_shape() {
        // The inner shapes that an inclusion adds refer to themselves, so they are there once more and not endlessly
        let schema = load("<S> { $<l> <p> { &<l> } ? }".to_owned()).unwrap();
        assert_eq!(schema.shapes_counter(), 1 + 2);
        let schema = load("<S> { $<l> <p> { <q> { &<l> } } }".to_owned()).unwrap();
        assert_eq!(schema.shapes_counter(), 1 + 2 * 2);
    }

    #[test]
    fn labels_of_inner_shapes_and_inclusions_in_the_start() {
        assert!(load("<S> { <p> { $<l> <q> . } } <T> { &<l> }".to_owned()).is_ok());
        assert!(load("start = { &<l> } <S> { $<l> <p> . }".to_owned()).is_ok());
    }

    #[test]
    fn long_chains_of_inclusions_and_those_that_double_are_refused() {
        let chain = |end: usize, part: fn(usize) -> String| {
            let shapes = each(end, |at| format!("<T{at}> {{ $<l{at}> ( {} ) }}\n", part(at + 1)));
            load(format!("<S> {{ &<l0> }} {shapes} <T> {{ $<l{end}> <p> . }}"))
        };
        let once = |next| format!("<p> . ; &<l{next}>");
        assert!(chain(200, once).is_ok());
        let error = chain(5_000, once).unwrap_err();
        assert!(error.contains("nested more than 512 levels deep"), "{error}");
        let twice = |next| format!("&<l{next}> ; &<l{next}>");
        assert!(chain(8, twice).is_ok());
        let error = chain(60, twice).unwrap_err();
        assert!(error.starts_with("Inclusions (&label) add more than 262144"), "{error}");
    }
}
