//! What an expression has inside parentheses is not lost when the parentheses
//! have a cardinality, a label, annotations or semantic actions too.

use rudof_iri::IriS;
use shex_ast::ShExParser;
use shex_ast::ast::Schema;

fn shapes(schema: &Schema) -> String {
    format!("{:?}", schema.shapes())
}

/// The shape of `shape_expr` in ShExC, which has to be the one of `json` in ShExJ.
fn same(shape_expr: &str, json: &str) {
    let base = IriS::new_unchecked("http://e/");
    let src = format!("prefix : <http://e/>\n:S {shape_expr}");
    let compact = ShExParser::parse(&src, None, &base).unwrap();
    let json = format!(
        r#"{{ "@context": "http://www.w3.org/ns/shex.jsonld", "type": "Schema",
              "shapes": [ {{ "type": "ShapeDecl", "id": "http://e/S", "shapeExpr": {json} }} ] }}"#
    );
    let json: Schema = serde_json::from_str(&json).unwrap();
    assert_eq!(shapes(&compact), shapes(&json), "{shape_expr}");
}

fn constraint(predicate: &str, more: &str) -> String {
    format!(r#"{{ "type": "TripleConstraint", "predicate": "http://e/{predicate}" {more} }}"#)
}

fn shape(expression: &str) -> String {
    format!(r#"{{ "type": "Shape", "expression": {expression} }}"#)
}

fn actions(codes: &[&str]) -> String {
    let acts = codes
        .iter()
        .map(|code| format!(r#"{{ "type": "SemAct", "name": "http://e/act", "code": "{code}" }}"#));
    format!(r#", "semActs": [ {} ]"#, acts.collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_and_annotations_of_the_parentheses_come_last() {
        same(
            "{ ( ( :p . %:act{1%} ) %:act{2%} ) %:act{3%} %:act{4%} }",
            &shape(&constraint("p", &actions(&["1", "2", "3", "4"]))),
        );
        let annotation = |object: &str| {
            format!(r#"{{ "type": "Annotation", "predicate": "http://e/note", "object": "http://e/{object}" }}"#)
        };
        let both = format!(r#", "annotations": [ {}, {} ]"#, annotation("a"), annotation("b"));
        same("{ ( :p . // :note :a ) // :note :b }", &shape(&constraint("p", &both)));
    }

    #[test]
    fn a_cardinality_or_label_of_its_own_stays() {
        let group =
            |inner: &str, more: &str| shape(&format!(r#"{{ "type": "EachOf", "expressions": [ {inner} ] {more} }}"#));
        same(
            "{ ( :p .{2} )* }",
            &group(&constraint("p", r#", "min": 2, "max": 2"#), r#", "min": 0, "max": -1"#),
        );
        same("{ ( :p .{2} ) }", &shape(&constraint("p", r#", "min": 2, "max": 2"#)));
        same("{ ( :p . )* }", &shape(&constraint("p", r#", "min": 0, "max": -1"#)));
        same(
            "{ $:outer ( $:inner :p . ) }",
            &group(
                &constraint("p", r#", "id": "http://e/inner""#),
                r#", "id": "http://e/outer""#,
            ),
        );
    }

    #[test]
    fn an_and_goes_on_without_parentheses() {
        let and = |parts: &[&str]| format!(r#"{{ "type": "ShapeAnd", "shapeExprs": [ {} ] }}"#, parts.join(", "));
        let iri = r#"{ "type": "NodeConstraint", "nodeKind": "iri" }"#;
        let p = shape(&constraint("p", ""));
        let q = shape(&constraint("q", ""));
        same("IRI { :p . } AND { :q . }", &and(&[iri, &p, &q]));
        same("( IRI { :p . } ) AND { :q . }", &and(&[&and(&[iri, &p]), &q]));
        same("{ :q . } AND IRI { :p . }", &and(&[&q, &and(&[iri, &p])]));
        let value = |json: &str| shape(&constraint("r", &format!(r#", "valueExpr": {json}"#)));
        same("{ :r IRI { :p . } AND { :q . } }", &value(&and(&[iri, &p, &q])));
        same(
            "{ :r ( IRI { :p . } ) AND { :q . } }",
            &value(&and(&[&and(&[iri, &p]), &q])),
        );
    }
}
