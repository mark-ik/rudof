//! A caller can give the schemas that others import, so that no file and no server is asked for them.

use rudof_iri::IriS;
use shex_ast::ir::external_resolver::ExternalShapeResolverRegistry;
use shex_ast::ir::semantic_actions_registry::SemanticActionsRegistry;
use shex_ast::ir::{ast2ir::AST2IR, map_state::MapState, schema_ir::SchemaIR};
use shex_ast::{ResolveMethod, ShExParser, ast::Schema};
use std::sync::Arc;

fn read(address: &str, schema: &str) -> Result<(IriS, Schema), String> {
    let address = IriS::new_unchecked(address);
    let schema = ShExParser::parse(schema, Some(address.clone()), &address).map_err(|error| error.to_string())?;
    Ok((address, schema))
}

/// Compiles the first schema with the others as the only ones that can be imported.
fn compile(schemas: &[(&str, &str)]) -> Result<SchemaIR, String> {
    let schemas: Result<Vec<_>, _> = schemas.iter().map(|(address, schema)| read(address, schema)).collect();
    let mut schemas = schemas?.into_iter();
    let (address, schema) = schemas.next().unwrap();
    let given = ResolveMethod::Given(Arc::new(schemas.collect()));
    let mut compiled = SchemaIR::new(SemanticActionsRegistry::default());
    AST2IR::new(&given, MapState::default())
        .compile(
            &schema,
            &address,
            &Some(address.clone()),
            &mut compiled,
            &ExternalShapeResolverRegistry::default(),
        )
        .map(|()| compiled)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: (&str, &str) = ("http://a.example/first", "import <second> <A> { <p> @<B> }");

    #[test]
    fn schemas_import_each_other() {
        let second = ("http://a.example/second", "import <third> <B> { <p> @<C> }");
        let third = (
            "http://a.example/third",
            "import <first> import <second> <C> { <p> @<A> }",
        );
        let schema = compile(&[FIRST, second, third, FIRST]).unwrap();
        // The first one is also there as an imported schema
        assert_eq!(schema.imported_schemas().len(), 3);
    }

    /// As other addresses in the schema.
    #[test]
    fn an_import_can_have_a_prefix_or_a_base() {
        let there = ("http://b.example/dir/second", "<B> { <p> . }");
        for import in [
            "import <http://b.example/dir/second>",
            "prefix b: <http://b.example/dir/> import b:second",
            "base <http://b.example/dir/> import <second>",
            "base <http://b.example/> base <dir/> import <second>",
        ] {
            let first = format!("{import} <http://a.example/A> {{ <http://a.example/p> @<http://b.example/dir/B> }}");
            let schema = compile(&[("http://a.example/first", &first), there]);
            let imported = schema.map(|schema| schema.imported_schemas().clone());
            assert_eq!(imported, Ok(vec![IriS::new_unchecked(there.0)]), "{import}");
        }
        let unknown = compile(&[("http://a.example/first", "import b:second"), there]).unwrap_err();
        assert!(unknown.contains("refix"), "{unknown}");
    }

    #[test]
    fn nothing_else_is_imported() {
        let error = compile(&[FIRST]).unwrap_err();
        assert_eq!(
            error,
            "The schema imports http://a.example/second, which is not among the given ones"
        );
    }

    #[test]
    fn a_long_chain_of_imports_needs_no_large_stack() {
        let chain = || {
            let schemas: Vec<_> = (0..=2_000)
                .map(|at| {
                    let import = if at < 2_000 {
                        format!("import <{}>", at + 1)
                    } else {
                        String::new()
                    };
                    (format!("http://a.example/{at}"), format!("{import} <S{at}> {{ }}"))
                })
                .collect();
            let schemas: Vec<_> = schemas.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            compile(&schemas).unwrap().imported_schemas().len()
        };
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        assert_eq!(thread.spawn(chain).unwrap().join().unwrap(), 2_000);
    }
}
