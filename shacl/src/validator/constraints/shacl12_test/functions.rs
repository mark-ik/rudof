//! The functions that a shapes graph defines for its node expressions.

use super::{PREFIXES, conforms, local, parse};
use crate::ir::{IRNodeExpr, IRSchema, Scope};
use crate::rdf::{ShaclParser, ShaclWriter};
use crate::validator::engine::{Engine, NativeEngine};
use crate::validator::{RecursionSemantics, ShaclConfig};
use oxrdf::{NamedNode, Term};
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, RDFFormat};
use rudof_rdf::rdf_impl::OxigraphInMemory;
use sparql_service::RdfData;

/// `:root` finds the top of a hierarchy, and `:first` the nodes of one or two expressions.
const FUNCTIONS: &str = "
    :root a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression ;
        sh:parameter [ sh:path shnex:arg0 ] ;
        sh:bodyExpression [
            shnex:if [ shnex:exists [ shnex:pathValues :parent ; shnex:focusNode [ shnex:arg 0 ] ] ] ;
            shnex:then [ :root ( [ shnex:pathValues :parent ; shnex:focusNode [ shnex:arg 0 ] ] ) ] ;
            shnex:else [ shnex:arg 0 ] ] .
    :Both a sh:NamedParameterExpressionFunction ; rdfs:subClassOf sh:NamedParameterExpression ;
        sh:parameter [ sh:path :first ; sh:keyParameter true ], [ sh:path :second ; sh:optional true ] ;
        sh:bodyExpression [ shnex:concat ( [ shnex:arg :first ] [ shnex:arg :second ] ) ] .
    :c :parent :b . :b :parent :a .
";

fn list_function(name: &str, body: &str) -> String {
    format!(
        "{name} a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression ;
             sh:bodyExpression {body} ."
    )
}

fn named_function(name: &str, parameters: &str, body: &str) -> String {
    format!(
        "{name} a sh:NamedParameterExpressionFunction ; rdfs:subClassOf sh:NamedParameterExpression ;
             sh:parameter {parameters} ; sh:bodyExpression {body} ."
    )
}

/// The output nodes of `expr` for the focus node `focus`, or for none, in the shapes graph `graph`.
pub(super) fn evaluate(expr: &str, graph: &str, focus: Option<&str>) -> Result<String, String> {
    let mut rdf = parse(&format!("{graph} :test :expr {expr} ."));
    rdf.check_store().map_err(|e| e.to_string())?;
    let mut parser = ShaclParser::new(rdf.clone());
    let ast = parser.parse().map_err(|e| format!("parse: {e}"))?;
    let test = NamedNode::new_unchecked("http://example.org/test").into();
    let values = rdf.objects_for(&test, &NamedNode::new_unchecked("http://example.org/expr"));
    let values = values.map_err(|e| e.to_string())?;
    let values = values.iter().map(|term| parser.parse_node_expr(term));
    let expr: Vec<_> = values.collect::<Result<_, _>>().map_err(|e| format!("parse: {e}"))?;
    let mut ir = IRSchema::compile(&ast).map_err(|e| format!("compile: {e}"))?;
    let expr = IRNodeExpr::compile(&expr[0], &ast, &mut ir).map_err(|e| format!("compile: {e}"))?;

    let mut engine = NativeEngine::new(RecursionSemantics::default());
    let focus = focus.map(|name| Term::from(NamedNode::new_unchecked(format!("http://example.org/{name}"))));
    let nodes = expr.evaluate(&rdf, focus.as_ref(), &Scope::default(), &mut engine, &ir);
    let state = Engine::<RdfData>::node_expr_state(&mut engine);
    assert_eq!(state.depth, 0);
    let nodes = nodes.map_err(|e| e.to_string())?.into_iter().map(Object::try_from);
    let nodes: Vec<_> = nodes.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    Ok(nodes.iter().map(local).collect::<Vec<_>>().join(" "))
}

#[test]
fn a_function_reads_its_arguments() {
    for (expr, nodes) in [
        ("[ :root ( :c ) ]", "a"),
        ("[ :root ( [ shnex:var \"focusNode\" ] ) ]", "a"),
        // An argument that is not in a list
        ("[ :root :c ]", "a"),
        ("[ :root [ shnex:pathValues :parent ] ]", "a"),
        // An argument without an output node, and one that is not there
        ("[ :root ( [ ] ) ]", ""),
        ("[ :root () ]", ""),
        ("[ :first ( :a :b ) ]", "a b"),
        ("[ :first ( :a :b ) ; :second [ :root :b ] ]", "a b a"),
        (
            "[ :first [ shnex:var \"focusNode\" ] ; :second [ shnex:pathValues :parent ] ]",
            "c b",
        ),
        // Outside of the body of a function there is no argument
        ("[ shnex:arg 0 ]", ""),
        ("[ shnex:arg :first ]", ""),
    ] {
        assert_eq!(evaluate(expr, FUNCTIONS, Some("c")).as_deref(), Ok(nodes), "{expr}");
    }
}

#[test]
fn an_argument_does_not_see_the_arguments_of_the_function_that_passes_it_on() {
    let functions = [
        named_function(
            ":Outer",
            "[ sh:path :outer ; sh:keyParameter true ]",
            "[ shnex:concat ( :a [ :first [ shnex:arg :outer ] ] ) ]",
        ),
        // The arguments of a list function are nodes, which it can pass on
        list_function(":listOuter", "[ shnex:concat ( [ :root ( [ shnex:arg 0 ] ) ] ) ]"),
        FUNCTIONS.to_owned(),
    ]
    .join("\n");
    assert_eq!(evaluate("[ :outer :b ]", &functions, None).as_deref(), Ok("a"));
    assert_eq!(evaluate("[ :listOuter :b ]", &functions, None).as_deref(), Ok("a"));
}

#[test]
fn an_argument_or_a_body_with_several_output_nodes_is_a_failure() {
    let functions = [
        list_function(":pair", "[ shnex:arg 1 ]"),
        list_function(":several", "( 1 2 )"),
    ]
    .join("\n");
    for (expr, error) in [
        ("[ :pair ( ( :a :b ) :c ) ]", "the one at 0 got 2"),
        // A failure goes before an argument without an output node, whatever their order
        ("[ :pair ( ( :a :b ) [ ] ) ]", "the one at 0 got 2"),
        ("[ :pair ( [ ] ( :a :b ) ) ]", "the one at 1 got 2"),
        ("[ :several ( 1 ) ]", "at most one node"),
    ] {
        let result = evaluate(expr, &functions, None);
        assert!(matches!(&result, Err(e) if e.contains(error)), "{expr}: {result:?}");
    }
    assert_eq!(evaluate("[ :pair ( [ ] :a ) ]", &functions, None).as_deref(), Ok(""));
}

#[test]
fn a_function_that_calls_itself_without_an_end_is_a_failure() {
    let functions = [
        list_function(":loop", "[ :loop ( [ shnex:arg 0 ] ) ]"),
        named_function(
            ":Again",
            "[ sh:path :again ; sh:keyParameter true ]",
            "[ :again [ shnex:arg :again ] ]",
        ),
    ]
    .join("\n");
    for expr in ["[ :loop ( 1 ) ]", "[ :again 1 ]"] {
        let result = evaluate(expr, &functions, None);
        assert!(
            matches!(&result, Err(e) if e.contains("levels deep")),
            "{expr}: {result:?}"
        );
    }
}

#[test]
fn an_expression_that_needs_the_focus_node_fails_without_one() {
    for expr in [
        "[ shnex:var \"focusNode\" ]",
        "[ shnex:pathValues :parent ]",
        "[ shnex:flatMap :a ]",
        "[ :root ( [ shnex:pathValues :parent ] ) ]",
        "[ :first [ shnex:var \"focusNode\" ] ]",
    ] {
        let result = evaluate(expr, FUNCTIONS, None);
        assert!(
            matches!(&result, Err(e) if !e.starts_with("parse")),
            "{expr}: {result:?}"
        );
    }
    for (expr, nodes) in [
        ("[ shnex:var \"other\" ]", ""),
        ("[ shnex:pathValues :parent ; shnex:focusNode :c ]", "b"),
        (
            "[ shnex:flatMap [ shnex:var \"focusNode\" ] ; shnex:nodes ( :a :b ) ]",
            "a b",
        ),
    ] {
        assert_eq!(evaluate(expr, FUNCTIONS, None).as_deref(), Ok(nodes), "{expr}");
    }
}

#[test]
fn ill_formed_functions_and_calls_are_errors() {
    let key = |path: &str| format!("[ sh:path {path} ; sh:keyParameter true ]");
    for functions in [
        list_function(":f", "1, 2"),
        // No key parameter, one that identifies a built-in expression, and one of another function
        named_function(":F", "[ sh:path :f ]", "1"),
        named_function(":F", "[ sh:path :f ; sh:keyParameter false ]", "1"),
        named_function(":F", &key("shnex:count"), "1"),
        named_function(":F", &key("sh:select"), "1"),
        [
            named_function(":F", &key(":f"), "1"),
            named_function(":G", &key(":f"), "1"),
        ]
        .join("\n"),
        // The path of a parameter is an IRI
        named_function(":F", "[ sh:keyParameter true ]", "1"),
        named_function(":F", &key("( :a :b )"), "1"),
        named_function(":F", &key(":f, :g"), "1"),
    ] {
        assert!(ShaclParser::new(parse(&functions)).parse().is_err(), "{functions}");
    }

    let functions = [
        FUNCTIONS,
        &named_function(":Other", &key(":other"), "1"),
        // Without a body, a declaration only documents a function
        ":undefined a sh:ListParameterExpressionFunction ; rdfs:subClassOf sh:ListParameterExpression .",
    ]
    .join("\n");
    for expr in [
        "[ :first 1 ; :other 2 ]",
        "[ :first 1 ; :second 2, 3 ]",
        "[ :undefined ( 1 ) ]",
        "[ :root ( :a ) ; :first 1 ; :other 2 ]",
        "[ shnex:arg \"0\" ]",
        "[ shnex:arg 0, 1 ]",
    ] {
        let result = evaluate(expr, &functions, None);
        assert!(
            matches!(&result, Err(e) if e.starts_with("parse")),
            "{expr}: {result:?}"
        );
    }
}

#[test]
fn validation_calls_functions_and_writes_them_back() {
    let functions = [
        // The anonymous shape is only reached through the function
        named_function(
            ":InClass",
            "[ sh:path :inClass ; sh:keyParameter true ]",
            "[ shnex:exists [ shnex:nodes [ shnex:arg :inClass ] ; shnex:filterShape [ sh:class :C ] ] ]",
        ),
        list_function(
            ":isInClass",
            "[ shnex:exists [ shnex:nodes [ shnex:arg 0 ] ; shnex:filterShape [ sh:class :C ] ] ]",
        ),
        ":a a :C . :i a :D . :j a :E . :S :about :i, :j .".to_owned(),
        FUNCTIONS.to_owned(),
    ]
    .join("\n");
    for (shape, expected) in [
        (
            "sh:targetNode :c ; sh:expression [ :inClass [ :root ( [ shnex:var \"focusNode\" ] ) ] ]",
            true,
        ),
        (
            "sh:targetNode :c ; sh:expression [ :inClass [ shnex:var \"focusNode\" ] ]",
            false,
        ),
        // Only the arguments of a list function see the variables of the expression that calls it
        (
            "sh:targetNode :c ; sh:expression [ :isInClass ( [ :root ( [ shnex:var \"value\" ] ) ] ) ]",
            true,
        ),
        (
            "sh:targetNode :a ; sh:expression [ :inClass [ shnex:var \"value\" ] ]",
            false,
        ),
        (
            "sh:targetNode :c ; sh:class :D ; sh:deactivated [ :inClass [ shnex:var \"focusNode\" ] ]",
            false,
        ),
        (
            "sh:targetNode :a ; sh:class :D ; sh:deactivated [ :inClass [ shnex:var \"focusNode\" ] ]",
            true,
        ),
        ("sh:targetNode [ :root :c ] ; sh:class :C", true),
        ("sh:targetNode [ :first ( :a :b ) ] ; sh:class :C", false),
        // The focus node of a target expression is the shape
        ("sh:targetNode [ shnex:pathValues :about ] ; sh:class :D", false),
        ("sh:targetNode [ shnex:pathValues :about ] ; sh:nodeKind sh:IRI", true),
        ("sh:targetNode [ shnex:instancesOf ( :D :E ) ] ; sh:class :D", false),
        (
            "sh:targetNode [ shnex:instancesOf [ shnex:pathValues rdf:type ; shnex:focusNode :i ] ] ; sh:class :D",
            true,
        ),
    ] {
        let graph = format!("{functions} :S a sh:NodeShape ; {shape} .");
        let config = ShaclConfig::default();
        assert_eq!(conforms(&graph, &config), expected, "{shape}");

        let turtle = rewritten(&graph);
        let data = ":c :parent :b . :b :parent :a . :a a :C . :i a :D . :j a :E . :S :about :i, :j .";
        assert_eq!(
            conforms(&format!("{turtle}\n{PREFIXES}{data}"), &config),
            expected,
            "{shape}: {turtle}"
        );
    }
}

#[test]
fn a_shape_that_depends_on_itself_through_a_function_is_refused() {
    let functions = [
        list_function(":conforms", "[ :indirect ( [ shnex:arg 0 ] ) ]"),
        list_function(
            ":indirect",
            "[ shnex:exists [ shnex:nodes [ shnex:arg 0 ] ; shnex:filterShape :S ] ]",
        ),
    ]
    .join("\n");
    let graph = format!("{functions} :S a sh:NodeShape ; sh:expression [ :conforms ( [ shnex:var \"value\" ] ) ] .");
    let ast = ShaclParser::new(parse(&graph)).parse().unwrap();
    let error = IRSchema::compile(&ast).unwrap_err().to_string();
    assert!(error.contains("negative cycles"), "{error}");
}

/// The shapes graph `graph` as [`ShaclWriter`] writes it.
pub(super) fn rewritten(graph: &str) -> String {
    let schema: IRSchema = ShaclParser::new(parse(graph)).parse().unwrap().try_into().unwrap();
    let mut writer = ShaclWriter::<OxigraphInMemory>::new();
    writer.register(&schema).unwrap();
    let mut turtle = Vec::new();
    writer.serialize(&RDFFormat::Turtle, &mut turtle).unwrap();
    String::from_utf8(turtle).unwrap()
}
