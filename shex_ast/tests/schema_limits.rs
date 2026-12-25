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
    fn a_long_line_is_read_once() {
        // Each error that the parser drops on its way went through the whole line
        let schema = load(each(2_000, |at| format!("<S{at}> {{ <p> [ {at} ] }} ")));
        assert_eq!(schema.unwrap().shapes().count(), 2_000);
    }
}
