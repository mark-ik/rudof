//! Semantic actions of a group of triple constraints, and of a shape. They run
//! once a match gives the group a part, and a match that they refuse is none.

use std::sync::{Arc, Mutex, PoisonError};

use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::actions::semantic_action_error::SemanticActionError;
use shex_ast::ir::actions::semantic_action_extension::SemanticActionExtension;
use shex_ast::ir::semantic_action_context::SemanticActionContext;
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ir::ast2ir::AST2IR};
use shex_validation::{Validator, ValidatorConfig};

const BASE: &str = "http://a.example/";

/// Notes the code of each action with its subject, and refuses the code `no`. For the code `triple` it notes the
/// whole triple.
#[derive(Debug, Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl SemanticActionExtension for Log {
    fn action_iri(&self) -> IriS {
        IriS::new_unchecked("http://a.example/log")
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn run_action(&self, code: Option<&str>, context: &SemanticActionContext) -> Result<(), SemanticActionError> {
        let code = code.unwrap_or_default();
        let name = |iri: Option<String>| iri.unwrap_or_default().trim_start_matches(BASE).to_owned();
        let subject = name(context.s().map(|node| node.to_string()));
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log.push(match code {
            "triple" => {
                let predicate = name(context.p().map(|pred| pred.iri().to_string()));
                let object = name(context.o().map(|node| node.to_string()));
                format!("{subject} {predicate} {object}")
            },
            _ => format!("{subject} {code}"),
        });
        match code {
            "no" => Err(SemanticActionError::FailAction { message: code.into() }),
            _ => Ok(()),
        }
    }
}

/// Whether `:x` with a `:p` and a `:q` conforms to the shape, and which actions ran.
fn validate(shape: &str) -> (bool, Vec<String>) {
    validate_over(":x :p 1 ; :q 2 .", shape)
}

fn validate_over(data: &str, shape: &str) -> (bool, Vec<String>) {
    let log = Log::default();
    let conforms = validate_with(data, &format!(":S {shape}"), &log, &ValidatorConfig::default());
    let ran = log.0.lock().unwrap().clone();
    (conforms, ran)
}

/// Whether `:x` conforms to `:S` of a schema, which is compiled with `log` as the one that runs actions.
fn validate_with(data: &str, schema: &str, log: &Log, config: &ValidatorConfig) -> bool {
    let base = IriS::new_unchecked(BASE);
    let ast = ShExParser::parse(&format!("prefix : <{BASE}>\n{schema}"), None, &base).expect("parse schema");
    let registry = SemanticActionsRegistry::new().with(vec![Box::new(log.clone())]);
    let mut schema = SchemaIR::new(registry.clone());
    AST2IR::with_registry(&ResolveMethod::default(), Arc::new(registry))
        .compile(
            &ast,
            &base,
            &Some(base.clone()),
            &mut schema,
            config.external_resolvers(),
        )
        .expect("compile to IR");
    let data = format!("prefix : <{BASE}>\n{data}");
    let graph = OxigraphInMemory::from_str(&data, &RDFFormat::Turtle, None, &ReaderMode::Strict).expect("parse graph");
    let node = Node::parse(&format!("{BASE}x"), None).expect("parse focus");
    let label = ShapeLabel::iri(IriS::new_unchecked("http://a.example/S"));
    let result = Validator::new(&schema, config)
        .expect("validator")
        .validate_node_shape(&node, &label, &graph, &schema, &None)
        .expect("validate");
    result.get_info(&node, &label).expect("status").is_conformant()
}

#[track_caller]
fn runs(shape: &str, actions: &[&str]) {
    let (conforms, ran) = validate(shape);
    assert!(conforms, "{shape}");
    assert_eq!(ran, actions, "{shape}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_groups_come_before_outer_ones_and_the_shape() {
        runs("{ ( :p . ; :q . ) %:log{group%} }", &["x group"]);
        runs(
            "{ ( ( :p . ; :q . ) %:log{inner%} ; :r . ? ) %:log{outer%} } %:log{shape%}",
            &["x inner", "x outer", "x shape"],
        );
    }

    #[test]
    fn an_action_of_a_triple_constraint_sees_the_triple() {
        let data = ":x :p :y . :z :q :x .";
        let once = |shape: &str| {
            let (conforms, mut ran) = validate_over(data, shape);
            assert!(conforms, "{shape}");
            ran.dedup();
            ran
        };
        let triples = ["x p y", "z q x"];
        assert_eq!(once("{ :p . %:log{triple%} }"), triples[..1]);
        assert_eq!(once("{ ^:q . %:log{triple%} }"), triples[1..]);
        let extended = "EXTENDS @:T { ^:q . %:log{triple%} } :T { :p . %:log{triple%} }";
        let mut ran = once(extended);
        ran.sort();
        ran.dedup();
        assert_eq!(ran, triples);
    }

    #[test]
    fn actions_run_in_the_order_of_the_schema() {
        let names = ["h", "b", "e", "a", "g", "c", "f", "d"];
        let constraints = names.map(|name| match name {
            "e" | "c" => format!("^:{name} . %:log{{triple%}}"),
            _ => format!(":{name} . %:log{{triple%}}"),
        });
        let data = ":x :a 1 ; :b 1 ; :d 1 ; :f 1 ; :g 1 ; :h 1 . :z :c :x ; :e :x .";
        let (conforms, ran) = validate_over(data, &format!("{{ {} }}", constraints.join(" ; ")));
        assert!(conforms);
        let ran: Vec<_> = ran.iter().filter_map(|it| it.split(' ').nth(1)).collect();
        assert_eq!(ran, names);
    }

    #[test]
    fn a_check_can_have_a_registry_of_its_own() {
        let data = ":x :p 1 ; :q 2 .";
        for (schema, all) in [
            (
                "%:log{start%} :S { :p . %:log{triple%} ; ( :q @:V ) %:log{group%} } %:log{shape%} :V [2] %:log{value%}",
                5,
            ),
            (
                "%:log{start%} :S EXTENDS @:T { :q . %:log{triple%} } %:log{shape%} :T { :p . %:log{triple%} } %:log{T%}",
                5,
            ),
        ] {
            let ran = |log: &Log| {
                let mut ran = log.0.lock().unwrap().clone();
                ran.sort();
                ran.dedup();
                ran
            };
            let compiled = Log::default();
            assert!(validate_with(data, schema, &compiled, &ValidatorConfig::default()));
            let usual = ran(&compiled);
            assert_eq!(usual.len(), all, "{usual:?}");

            let (compiled, own) = (Log::default(), Log::default());
            let registry = SemanticActionsRegistry::new().with(vec![Box::new(own.clone())]);
            let config = ValidatorConfig::default().with_semantic_actions(registry);
            assert!(validate_with(data, schema, &compiled, &config));
            assert_eq!((ran(&compiled), ran(&own)), (vec![], usual));
        }
    }

    #[test]
    fn a_match_without_values_runs_them_too() {
        runs("{ :r . ? } %:log{shape%}", &["x shape"]);
        runs("{ } %:log{shape%}", &["x shape"]);
        let included = "{ :p . ; :q . ; &:e } :T { $:e ( :r . ? ; :s . ? ) %:log{included%} }";
        runs(included, &["x included"]);
    }

    #[test]
    fn only_the_alternative_that_matches_runs_its_actions() {
        runs(
            "{ ( :p . ; :r . ) %:log{first%} | ( :p . ; :q . ) %:log{second%} }",
            &["x second"],
        );
        runs("{ ( :p . | :r . ) %:log{either%} ; :q . }", &["x either"]);
    }

    #[test]
    fn a_group_that_is_left_out_runs_only_its_own_actions() {
        // The empty match is one of the matches of an optional group, but it has no part for what is inside.
        runs(
            "{ :p . ; :q . ; ( ( :r . ; :s . ) %:log{inside%} ; :t . )? %:log{optional%} }",
            &["x optional"],
        );
    }

    #[test]
    fn a_match_that_an_action_refuses_is_none() {
        assert_eq!(
            validate("{ ( :p . ; :q . ) %:log{no%} }"),
            (false, vec!["x no".to_owned()])
        );
        assert!(!validate("{ :p . ; :q . } %:log{no%}").0);
        runs(
            "{ ( :p . ; :q . ) %:log{no%} | ( :p . ; :q . ) %:log{yes%} }",
            &["x no", "x yes"],
        );
    }

    #[test]
    fn a_match_among_many_ways_can_be_refused_too() {
        // Each of the seven values fits all four constraints.
        let validate = |second: &str| {
            let shape = "{ ( :p . {3} ; :p . {4} ) %:log{no%} | ( :p . {2} ; :p . {5} ) %:log{SECOND%} }";
            validate_over(":x :p 1, 2, 3, 4, 5, 6, 7 .", &shape.replace("SECOND", second))
        };
        assert_eq!(validate("yes"), (true, vec!["x no".to_owned(), "x yes".to_owned()]));
        assert!(!validate("no").0);
    }
}
