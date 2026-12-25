//! The forms that a schema can have in JSON.

use shex_ast::ast::Schema;

fn schema(shapes: &str) -> Schema {
    let json = format!(r#"{{ "type": "Schema", "shapes": [{shapes}] }}"#);
    Schema::from_json_str(&json).unwrap_or_else(|error| panic!("{json}: {error}"))
}

/// The shape `<http://a.example/S>`, declared as in the newer drafts.
fn declared(shape_expr: &str) -> Schema {
    schema(&format!(
        r#"{{ "type": "ShapeDecl", "id": "http://a.example/S", "shapeExpr": {shape_expr} }}"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schema_does_not_need_a_context() {
        let with = r#"{ "@context": "http://www.w3.org/ns/shex.jsonld", "type": "Schema" }"#;
        let with = Schema::from_json_str(with).expect("schema");
        let without = Schema::from_json_str(r#"{ "type": "Schema" }"#).expect("schema");
        assert_eq!(with, without);
    }

    #[test]
    fn a_shape_can_have_its_label_itself() {
        let property = r#""expression": { "type": "TripleConstraint", "predicate": "http://a.example/p" }"#;
        let iri = r#"{ "type": "NodeConstraint", "nodeKind": "iri" }"#;
        for (kind, rest) in [
            ("Shape", property),
            ("Shape", r#""closed": true"#),
            ("NodeConstraint", r#""nodeKind": "iri""#),
            (
                "ShapeAnd",
                &format!(r#""shapeExprs": [{iri}, {{ "type": "Shape", {property} }}]"#),
            ),
            ("ShapeOr", &format!(r#""shapeExprs": [{iri}, "http://a.example/T"]"#)),
            ("ShapeNot", &format!(r#""shapeExpr": {iri}"#)),
            ("ShapeNot", r#""shapeExpr": "http://a.example/T""#),
        ] {
            let labelled = schema(&format!(
                r#"{{ "type": "{kind}", "id": "http://a.example/S", {rest} }}"#
            ));
            assert_eq!(
                labelled,
                declared(&format!(r#"{{ "type": "{kind}", {rest} }}"#)),
                "{kind} {rest}"
            );
        }
        let external = schema(r#"{ "type": "ShapeExternal", "id": "http://a.example/S" }"#);
        assert_eq!(external, declared(r#"{ "type": "ShapeExternal" }"#));
    }

    #[test]
    fn a_shape_without_a_label_or_a_type_is_an_error() {
        for shape in [
            r#"{ "type": "Shape" }"#,
            r#"{ "type": "ShapeDecl", "shapeExpr": { "type": "Shape" } }"#,
            r#"{ "id": "http://a.example/S" }"#,
            r#"{ "type": "ShapeDecl", "id": "http://a.example/S" }"#,
        ] {
            let json = format!(r#"{{ "type": "Schema", "shapes": [{shape}] }}"#);
            assert!(Schema::from_json_str(&json).is_err(), "{shape}");
        }
    }

    #[test]
    fn a_label_can_be_written_with_escapes() {
        let shapes = |shape: &str, part: &str| {
            schema(&format!(
                r#"{{ "type": "ShapeDecl", "id": "{shape}", "shapeExpr": {{ "type": "Shape", "expression": {{
                    "type": "TripleConstraint", "id": "{part}", "predicate": "http://a.example/p",
                    "valueExpr": "{shape}" }} }} }}"#
            ))
        };
        let escaped = shapes(r"http:\/\/a.example\/caf\u00e9", r"http:\/\/a.example\/\u00e9");
        assert_eq!(escaped, shapes("http://a.example/café", "http://a.example/é"));
    }

    #[test]
    fn only_a_label_that_begins_like_a_blank_node_is_one() {
        let named = |label: &str| {
            let schema = schema(&format!(r#"{{ "type": "Shape", "id": "{label}" }}"#));
            schema.shapes().expect("shapes")[0].id.to_string()
        };
        assert_eq!(named("http://a.example/x_:y"), "http://a.example/x_:y");
        assert_eq!(named("_:y"), "_:y");
    }
}
