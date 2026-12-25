//! Numbers and names of ShExC that are easy to read wrongly.

use rudof_iri::IriS;
use shex_ast::ShExParser;
use shex_ast::ast::Schema;

/// The schema with `:S` as the only shape, in ShExJ.
fn read(shape: &str) -> Result<serde_json::Value, String> {
    let base = IriS::new_unchecked("http://a.example/");
    let schema = format!("prefix : <http://a.example/>\n:S {shape}");
    let schema: Schema = ShExParser::parse(&schema, None, &base).map_err(|error| error.to_string())?;
    let schema = serde_json::to_value(&schema).map_err(|error| error.to_string())?;
    Ok(schema["shapes"][0]["shapeExpr"].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_keep_their_sign_and_their_zeros() {
        for (written, value) in [
            ("0.05", 0.05),
            ("-0.5", -0.5),
            ("+0.5", 0.5),
            (".5", 0.5),
            ("-.25", -0.25),
            ("1.0625", 1.0625),
            ("1234567890123456.5", 1_234_567_890_123_456.5),
        ] {
            let constraint = read(&format!("MININCLUSIVE {written}")).unwrap();
            assert_eq!(
                constraint["mininclusive"].as_f64(),
                Some(value),
                "{written}: {constraint}"
            );
        }
    }

    #[test]
    fn counts_are_not_negative_and_not_cut_off() {
        assert_eq!(read("{ :p . {2,3} }").unwrap()["expression"]["max"], 3);
        assert_eq!(read("LENGTH 5000000000").unwrap()["length"], 5_000_000_000_u64);
        for wrong in [
            "{ :p . {4294967297} }",
            "{ :p . {1,99999999999} }",
            "{ :p . {-1} }",
            "{ :p . {1,-1} }",
            "LENGTH -1",
            "MINLENGTH 99999999999999999999999",
            "xsd:decimal TOTALDIGITS -1",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_name_ends_with_a_dot_only_if_it_is_escaped() {
        // The dot is the value expression that takes everything
        for (written, predicate) in [
            ("{ :p.}", "http://a.example/p"),
            ("{ :p.q.}", "http://a.example/p.q"),
            (r"{ :p\. .}", "http://a.example/p."),
        ] {
            let constraint = &read(written).unwrap()["expression"];
            assert_eq!(constraint["predicate"], predicate, "{written}");
            assert!(constraint.get("valueExpr").is_none(), "{written}: {constraint}");
        }
    }

    #[test]
    fn a_name_can_begin_with_any_letter() {
        for name in ["\u{e9}t\u{e9}", "\u{540d}\u{524d}", "\u{10400}"] {
            let predicate = &read(&format!("{{ :{name} . }}")).unwrap()["expression"]["predicate"];
            assert_eq!(predicate, &format!("http://a.example/{name}"));
            assert_eq!(read(&format!("@_:{name}")).unwrap(), format!("_:{name}"));
        }
    }

    #[test]
    fn an_inner_shape_extends_others() {
        let shape = read("{ :p EXTENDS @:A EXTENDS @:B CLOSED { :q . } }").unwrap();
        let inner = &shape["expression"]["valueExpr"];
        let extended: Vec<_> = inner["extends"].as_array().unwrap().iter().collect();
        assert_eq!(extended, ["http://a.example/A", "http://a.example/B"], "{shape}");
        assert_eq!(inner["closed"], true);
    }
}
