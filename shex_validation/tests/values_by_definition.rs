//! The rules about single values (<https://shex.io/shex-semantics/#node-constraints>), each with values that keep to it
//! and values that do not.

use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, ShExParser, ir::ast2ir::AST2IR};
use shex_validation::{Engine, ValidatorConfig};

const PREFIXES: &str = "PREFIX : <http://a.example/>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
";

/// The values among these for which the check of the rule gives the other answer.
fn wrong(rule: &str, keep: &[&str], fail: &[&str]) -> Vec<String> {
    let base = IriS::new_unchecked("http://a.example/");
    let text = format!("{PREFIXES}<S> {{ <p> {rule} }}");
    let ast = ShExParser::parse(&text, Some(base.clone()), &base).unwrap_or_else(|error| panic!("{rule}: {error}"));
    let mut schema = SchemaIR::new(SemanticActionsRegistry::default());
    let externals = ValidatorConfig::default();
    AST2IR::new(&ResolveMethod::default(), MapState::default())
        .compile(
            &ast,
            &base,
            &Some(base.clone()),
            &mut schema,
            externals.external_resolvers(),
        )
        .unwrap_or_else(|error| panic!("{rule}: {error}"));
    let label = ShapeLabel::iri(IriS::new_unchecked("http://a.example/S"));
    let shape = schema.get_shape_label_idx(&label).expect("shape");
    let expected = keep
        .iter()
        .map(|it| (it, true))
        .chain(fail.iter().map(|it| (it, false)));
    let differs = |(value, keeps): (&&str, bool)| {
        let data = format!("{PREFIXES}<x> <p> {value} .");
        let graph = OxigraphInMemory::from_str(&data, &RDFFormat::Turtle, Some(base.as_str()), &ReaderMode::Lax)
            .unwrap_or_else(|error| panic!("{value}: {error}"));
        let node = Node::parse("http://a.example/x", None).expect("focus");
        let mut engine = Engine::new(&ValidatorConfig::default());
        let result = engine.check(&node, &shape, &schema, &graph).expect("check");
        (result.is_right() != keeps).then(|| format!("{value} {} {rule}", if keeps { "keeps to" } else { "fails" }))
    };
    expected.filter_map(differs).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Case<'a> = (&'a str, &'a [&'a str], &'a [&'a str]);

    fn check(cases: &[Case<'_>]) {
        let wrong: Vec<_> = cases
            .iter()
            .flat_map(|(rule, keep, fail)| wrong(rule, keep, fail))
            .collect();
        assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    // "Numeric constraints on non-numeric values fail." and "The operators <=, <, >= and > are evaluated after
    // performing numeric type promotion"
    #[test]
    fn numbers_are_compared_after_promotion() {
        let no_numbers = [
            "\"5\"",
            "true",
            ":a",
            "_:a",
            "\"a\"^^xsd:integer",
            "\"5\"^^:number",
            "\"300\"^^xsd:byte",
        ];
        let with = |more: &[&'static str]| [&no_numbers[..], more].concat();
        check(&[
            (
                "MININCLUSIVE 5",
                &[
                    "5",
                    "5.0",
                    "5e0",
                    "\"5\"^^xsd:int",
                    "\"6\"^^xsd:byte",
                    "\"7\"^^xsd:unsignedLong",
                    "\"5\"^^xsd:float",
                    "1e30",
                    "\"INF\"^^xsd:double",
                    "\"INF\"^^xsd:float",
                    "1000000000000000000000000000000",
                ],
                &with(&[
                    "4",
                    "4.99",
                    "4.99e0",
                    "\"4\"^^xsd:int",
                    "\"-5\"^^xsd:negativeInteger",
                    "-1e30",
                    "\"-INF\"^^xsd:double",
                    "\"NaN\"^^xsd:double",
                    "\"NaN\"^^xsd:float",
                    "-1000000000000000000000000000000",
                ]),
            ),
            (
                "MINEXCLUSIVE 5",
                &[
                    "6",
                    "5.01",
                    "5.01e0",
                    "\"6\"^^xsd:int",
                    "1e30",
                    "\"INF\"^^xsd:double",
                    "1000000000000000000000000000000",
                ],
                &with(&[
                    "5",
                    "5.0",
                    "5e0",
                    "\"5\"^^xsd:int",
                    "\"5\"^^xsd:float",
                    "-1e30",
                    "\"-INF\"^^xsd:double",
                    "\"NaN\"^^xsd:double",
                ]),
            ),
            (
                "MAXINCLUSIVE 5",
                &[
                    "5",
                    "5.0",
                    "5e0",
                    "\"5\"^^xsd:int",
                    "\"-6\"^^xsd:byte",
                    "-1e30",
                    "\"-INF\"^^xsd:double",
                    "\"-INF\"^^xsd:float",
                    "-1000000000000000000000000000000",
                ],
                &with(&[
                    "6",
                    "5.01",
                    "5.01e0",
                    "\"6\"^^xsd:int",
                    "1e30",
                    "\"INF\"^^xsd:double",
                    "\"INF\"^^xsd:float",
                    "\"NaN\"^^xsd:double",
                    "\"NaN\"^^xsd:float",
                    "1000000000000000000000000000000",
                ]),
            ),
            (
                "MAXEXCLUSIVE 5",
                &["4", "4.99", "4.99e0", "\"4\"^^xsd:int", "-1e30", "\"-INF\"^^xsd:double"],
                &with(&[
                    "5",
                    "5.0",
                    "5e0",
                    "\"5\"^^xsd:int",
                    "1e30",
                    "\"INF\"^^xsd:double",
                    "\"NaN\"^^xsd:double",
                ]),
            ),
            // 0.1 as a float is a little more than the decimal 0.1, and less than it as a double of the same digits
            (
                "MININCLUSIVE 0.1 MAXINCLUSIVE 0.1",
                &["0.1", "0.10", "1e-1", "\"0.1\"^^xsd:float"],
                &["0.11", "0.09", "\"0.11\"^^xsd:float"],
            ),
            (
                "MININCLUSIVE 1e-1 MAXINCLUSIVE 1e-1",
                &["0.1", "1e-1"],
                &["0.10000001", "\"0.10001\"^^xsd:float"],
            ),
            (
                "MININCLUSIVE 9007199254740993",
                &["9007199254740993", "9007199254740993.0"],
                &["9007199254740992", "9007199254740992.9"],
            ),
        ]);
    }

    // "totaldigits and fractiondigits constraints on values not derived from xsd:decimal fail", and "ignoring trailing
    // zeros"
    #[test]
    fn digits_are_those_of_the_canonical_form() {
        let none = [
            "1e0",
            "\"1\"^^xsd:float",
            "\"1\"",
            ":a",
            "_:a",
            "\"a\"^^xsd:integer",
            "\"INF\"^^xsd:double",
            "\"NaN\"^^xsd:double",
        ];
        let with = |more: &[&'static str]| [&none[..], more].concat();
        check(&[
            (
                "TOTALDIGITS 3",
                &[
                    "123",
                    "-123",
                    "+12",
                    "00012",
                    "1.23",
                    "-12.3",
                    "\"123\"^^xsd:int",
                    "\"123\"^^xsd:byte",
                    "\"123\"^^xsd:unsignedLong",
                    "\"-123\"^^xsd:negativeInteger",
                ],
                &with(&["1234", "-1234", "12.34", "\"1234\"^^xsd:int", "\"1234\"^^xsd:short"]),
            ),
            (
                "TOTALDIGITS 43",
                &[
                    "1000000000000000000000000000000000000000000",
                    "123.1234567890123456789012345678901234567891",
                ],
                &[
                    "10000000000000000000000000000000000000000000",
                    "1234.1234567890123456789012345678901234567891",
                ],
            ),
            (
                "FRACTIONDIGITS 1",
                &["5", "5.1", "-5.1", "5.10", "5.000", "\"5\"^^xsd:int", "\"5\"^^xsd:long"],
                &with(&["5.12", "-0.01"]),
            ),
        ]);
    }

    // "an XML schema string with a value of the lexical form of n can be cast to the target type"
    #[test]
    fn a_datatype_is_the_datatype_with_a_right_text() {
        check(&[
            (
                "xsd:integer",
                &[
                    "1",
                    "-1",
                    "+1",
                    "001",
                    "\"1000000000000000000000000000000000000000000\"^^xsd:integer",
                ],
                &[
                    "1.0",
                    "1e0",
                    "\"1\"",
                    "\"1\"^^xsd:int",
                    "\"1\"^^xsd:decimal",
                    "\"a\"^^xsd:integer",
                    "\"1.0\"^^xsd:integer",
                    "\"\"^^xsd:integer",
                    "\"1_000\"^^xsd:integer",
                    "\"+-1\"^^xsd:integer",
                    ":a",
                    "_:a",
                ],
            ),
            (
                "xsd:decimal",
                &[
                    "1.0",
                    "\"1\"^^xsd:decimal",
                    "\".5\"^^xsd:decimal",
                    "\"5.\"^^xsd:decimal",
                    "\"-0.0\"^^xsd:decimal",
                    "\"+1.5\"^^xsd:decimal",
                    "\"0.1234567890123456789012345678901234567890\"^^xsd:decimal",
                    "\"1234567890123456789012345678901234567890.5\"^^xsd:decimal",
                ],
                &[
                    "1",
                    "1e0",
                    "\"1e0\"^^xsd:decimal",
                    "\"1_000\"^^xsd:decimal",
                    "\".\"^^xsd:decimal",
                    "\"\"^^xsd:decimal",
                    "\"+-1\"^^xsd:decimal",
                    "\"1.1.1\"^^xsd:decimal",
                    "\"INF\"^^xsd:decimal",
                ],
            ),
            (
                "xsd:double",
                &[
                    "1e0",
                    "\"1\"^^xsd:double",
                    "\"1.\"^^xsd:double",
                    "\".5E-3\"^^xsd:double",
                    "\"INF\"^^xsd:double",
                    "\"-INF\"^^xsd:double",
                    "\"NaN\"^^xsd:double",
                    "\"1e400\"^^xsd:double",
                ],
                &[
                    "1",
                    "\"1\"^^xsd:float",
                    "\"inf\"^^xsd:double",
                    "\"-inf\"^^xsd:double",
                    "\"infinity\"^^xsd:double",
                    "\"nan\"^^xsd:double",
                    "\"-NaN\"^^xsd:double",
                    "\"1e\"^^xsd:double",
                    "\".\"^^xsd:double",
                    "\"e1\"^^xsd:double",
                    "\"\"^^xsd:double",
                    "\"1_0\"^^xsd:double",
                ],
            ),
            (
                "xsd:float",
                &[
                    "\"1\"^^xsd:float",
                    "\"INF\"^^xsd:float",
                    "\"NaN\"^^xsd:float",
                    "\"1e39\"^^xsd:float",
                ],
                &[
                    "1e0",
                    "\"inf\"^^xsd:float",
                    "\"Infinity\"^^xsd:float",
                    "\"nan\"^^xsd:float",
                    "\"a\"^^xsd:float",
                ],
            ),
            (
                "xsd:boolean",
                &["true", "false", "\"1\"^^xsd:boolean", "\"0\"^^xsd:boolean"],
                &["\"TRUE\"^^xsd:boolean", "\"\"^^xsd:boolean", "\"true\"", "1"],
            ),
            (
                "xsd:string",
                &["\"a\"", "\"\"", "\"a\"^^xsd:string"],
                &["\"a\"@en", "1", ":a", "\"a\"^^:string"],
            ),
            ("rdf:langString", &["\"a\"@en"], &["\"a\"", ":a"]),
            (
                "xsd:dateTime",
                &[
                    "\"2016-07-08T01:23:45Z\"^^xsd:dateTime",
                    "\"2016-07-08T01:23:45\"^^xsd:dateTime",
                    "\"2016-07-08T01:23:45.678+02:00\"^^xsd:dateTime",
                    "\"2016-02-29T24:00:00\"^^xsd:dateTime",
                ],
                &[
                    "\"2016-07-08\"^^xsd:dateTime",
                    "\"2015-02-29T00:00:00\"^^xsd:dateTime",
                    "\"2016-13-01T00:00:00\"^^xsd:dateTime",
                    "\"2016-07-08T25:00:00\"^^xsd:dateTime",
                    "\"2016-07-08T01:23\"^^xsd:dateTime",
                    "\"2016-07-08\"^^xsd:date",
                ],
            ),
            // From the example of 5.4.3
            (
                "xsd:date",
                &["\"2016-07-08\"^^xsd:date", "\"2016-07-08Z\"^^xsd:date"],
                &[
                    "\"2016-07-08T01:23:45Z\"^^xsd:dateTime",
                    "\"2016-07\"^^xsd:date",
                    "\"2016-02-30\"^^xsd:date",
                    "\"yesterday\"^^xsd:date",
                ],
            ),
            (
                "xsd:time",
                &["\"01:23:45\"^^xsd:time", "\"24:00:00Z\"^^xsd:time"],
                &["\"01:23\"^^xsd:time", "\"25:00:00\"^^xsd:time"],
            ),
            (
                "xsd:gYear",
                &["\"2016\"^^xsd:gYear", "\"-0044\"^^xsd:gYear"],
                &["\"16\"^^xsd:gYear", "\"2016-07\"^^xsd:gYear"],
            ),
            (
                "xsd:gYearMonth",
                &["\"2016-07\"^^xsd:gYearMonth"],
                &["\"2016-13\"^^xsd:gYearMonth"],
            ),
            ("xsd:gMonth", &["\"--07\"^^xsd:gMonth"], &["\"07\"^^xsd:gMonth"]),
            (
                "xsd:gMonthDay",
                &["\"--02-29\"^^xsd:gMonthDay"],
                &["\"--02-30\"^^xsd:gMonthDay"],
            ),
            ("xsd:gDay", &["\"---31\"^^xsd:gDay"], &["\"---32\"^^xsd:gDay"]),
            (
                "xsd:duration",
                &["\"P1Y2M3DT4H5M6.7S\"^^xsd:duration", "\"-P1D\"^^xsd:duration"],
                &["\"P\"^^xsd:duration", "\"1 day\"^^xsd:duration"],
            ),
            (
                "xsd:yearMonthDuration",
                &["\"P1Y\"^^xsd:yearMonthDuration"],
                &["\"P1D\"^^xsd:yearMonthDuration"],
            ),
            (
                "xsd:dayTimeDuration",
                &["\"PT1S\"^^xsd:dayTimeDuration"],
                &["\"P1Y\"^^xsd:dayTimeDuration"],
            ),
            (
                "xsd:dateTimeStamp",
                &["\"2016-07-08T01:23:45Z\"^^xsd:dateTimeStamp"],
                &["\"2016-07-08T01:23:45\"^^xsd:dateTimeStamp"],
            ),
            (
                "xsd:int",
                &["\"1\"^^xsd:int", "\"-2147483648\"^^xsd:int"],
                &["1", "\"2147483648\"^^xsd:int", "\"a\"^^xsd:int"],
            ),
            (
                "xsd:nonNegativeInteger",
                &[
                    "\"0\"^^xsd:nonNegativeInteger",
                    "\"-0\"^^xsd:nonNegativeInteger",
                    "\"+1\"^^xsd:nonNegativeInteger",
                ],
                &["\"-1\"^^xsd:nonNegativeInteger", "1"],
            ),
            (
                "xsd:unsignedByte",
                &["\"0\"^^xsd:unsignedByte", "\"255\"^^xsd:unsignedByte"],
                &["\"256\"^^xsd:unsignedByte", "\"-1\"^^xsd:unsignedByte"],
            ),
            (
                ":mine",
                &["\"anything\"^^:mine", "\"\"^^:mine"],
                &["\"anything\"", ":mine"],
            ),
        ]);
    }

    // "Let len = the number of unicode codepoints in lex"
    #[test]
    fn the_length_is_that_of_the_text() {
        check(&[
            (
                "LENGTH 3",
                &[
                    "\"abc\"",
                    "\"a😀é\"",
                    "\"abc\"@en",
                    "123",
                    "007",
                    "\"abc\"^^:mine",
                    "1.0",
                    "<a:b>",
                ],
                &["\"ab\"", "\"abcd\"", "12", "0123", ":abc", "true"],
            ),
            (
                "LENGTH 1",
                &["1", "\"1\"^^xsd:boolean", "\"a\"^^xsd:integer"],
                &["true", "01"],
            ),
            (
                "LENGTH 20",
                &["\"2016-07-08T01:23:45Z\"^^xsd:dateTime"],
                &[
                    "\"2016-07-08T01:23:45.000Z\"^^xsd:dateTime",
                    "\"2016-07-08T01:23:45+00:00\"^^xsd:dateTime",
                ],
            ),
            (
                "MINLENGTH 20",
                &[":12345678901234567890"],
                &["\"1234567890123456789\"", "1234567890123456789"],
            ),
            ("MAXLENGTH 3", &["\"\"", "\"abc\"", "123"], &["\"abcd\"", "1234", ":a"]),
        ]);
    }

    #[test]
    fn a_pattern_is_found_in_the_text() {
        check(&[
            (
                "/b/",
                &["\"abc\"", "\"abc\"@en", "<http://b.example/>", "\"abc\"^^:mine"],
                &["\"aBc\"", "\"\"", "1"],
            ),
            ("/b/i", &["\"abc\"", "\"aBc\""], &["\"ac\""]),
            ("/^[0-9]+$/", &["12", "\"12\"", "007"], &["1.2", "\"1a\"", "\"\""]),
            ("/^a.c$/", &["\"abc\""], &["\"a\\nc\"", "\"xabc\"", "\"abcx\""]),
            ("/^a.c$/s", &["\"abc\"", "\"a\\nc\""], &["\"a\\nc\\n\""]),
            ("/^b$/m", &["\"b\"", "\"a\\nb\\nc\""], &["\"a\\nbb\\nc\""]),
            ("/a b/x", &["\"ab\""], &["\"a b\""]),
            (
                "/^[01]$/",
                &["1", "\"1\"^^xsd:boolean", "\"0\"^^xsd:boolean"],
                &["true", "false"],
            ),
            (
                "/\\+00:00$/",
                &["\"2016-07-08T01:23:45+00:00\"^^xsd:dateTime"],
                &["\"2016-07-08T01:23:45Z\"^^xsd:dateTime"],
            ),
            ("/^http:\\/\\/a\\.example\\/.$/", &[":a"], &[":ab", "\"a\""]),
            ("/^\\u0061\\U0001F600$/", &["\"a😀\""], &["\"a\""]),
        ]);
    }

    #[test]
    fn the_kind_of_a_node_is_one_of_three() {
        check(&[
            ("IRI", &[":a"], &["_:a", "\"a\"", "1"]),
            ("BNODE", &["_:a", "[]"], &[":a", "\"a\""]),
            ("LITERAL", &["\"a\"", "1", "\"a\"@en"], &[":a", "_:a"]),
            ("NONLITERAL", &[":a", "_:a"], &["\"a\"", "1"]),
        ]);
    }

    // "vsv is an objectValue and n = vsv"
    #[test]
    fn a_value_is_the_same_term() {
        check(&[
            (
                "[ :a ]",
                &[":a", "<http://a.example/a>"],
                &[":b", "\"http://a.example/a\"", "_:a"],
            ),
            (
                "[ 1 ]",
                &["1", "\"1\"^^xsd:integer"],
                &["01", "+1", "1.0", "1e0", "\"1\"", "\"1\"^^xsd:int"],
            ),
            ("[ 01 ]", &["01"], &["1"]),
            ("[ 1.0 ]", &["1.0"], &["1.00", "1", "1e0", "\"1\"^^xsd:decimal"]),
            ("[ 1e0 ]", &["1e0"], &["1E0", "1.0e0", "1.0"]),
            (
                "[ true ]",
                &["true", "\"true\"^^xsd:boolean"],
                &["false", "\"1\"^^xsd:boolean", "\"true\""],
            ),
            ("[ \"true\"^^xsd:boolean ]", &["true"], &["\"1\"^^xsd:boolean"]),
            ("[ \"1\"^^xsd:boolean ]", &["\"1\"^^xsd:boolean"], &["true", "1"]),
            (
                "[ \"a\" ]",
                &["\"a\"", "\"a\"^^xsd:string"],
                &["\"a\"@en", "\"A\"", "\"a\"^^:mine", ":a"],
            ),
            ("[ \"a\"^^xsd:string ]", &["\"a\"", "\"a\"^^xsd:string"], &["\"a\"@en"]),
            ("[ \"a\"^^:mine ]", &["\"a\"^^:mine"], &["\"a\"", "\"a\"^^:yours"]),
            (
                "[ \"a\"@en ]",
                &["\"a\"@en", "\"a\"@EN"],
                &["\"a\"", "\"a\"@en-GB", "\"b\"@en"],
            ),
            ("[ \"a\"@en-gb ]", &["\"a\"@en-GB", "\"a\"@en-gb"], &["\"a\"@en"]),
            (
                "[ \"2016-07-08T01:23:45Z\"^^xsd:dateTime ]",
                &["\"2016-07-08T01:23:45Z\"^^xsd:dateTime"],
                &["\"2016-07-08T01:23:45+00:00\"^^xsd:dateTime"],
            ),
            (
                "[ \"NaN\"^^xsd:double ]",
                &["\"NaN\"^^xsd:double"],
                &["\"NaN\"^^xsd:float", "\"INF\"^^xsd:double"],
            ),
            ("[ \"5\"^^xsd:int ]", &["\"5\"^^xsd:int"], &["5", "\"05\"^^xsd:int"]),
            (
                "[ \"x\"^^xsd:integer ]",
                &["\"x\"^^xsd:integer"],
                &["\"y\"^^xsd:integer", "\"x\""],
            ),
        ]);
    }

    #[test]
    fn a_stem_starts_the_text() {
        check(&[
            (
                "[ <http://a.example/a>~ ]",
                &[":a", ":abc"],
                &[":b", "\"http://a.example/a\""],
            ),
            (
                "[ :a~ - :ab - :ac~ ]",
                &[":a", ":abc", ":ad"],
                &[":ab", ":ac", ":acd", ":b"],
            ),
            (
                "[ \"a\"~ ]",
                &["\"a\"", "\"abc\"", "\"abc\"@en", "\"abc\"^^:mine"],
                &["\"b\"", ":a", "<a:b>"],
            ),
            (
                "[ \"a\"~ - \"ab\" - \"ac\"~ ]",
                &["\"a\"", "\"abc\"", "\"ad\""],
                &["\"ab\"", "\"ac\"", "\"acd\"", "\"b\""],
            ),
            ("[ \"1\"~ ]", &["1", "12", "1.5"], &["2", "01"]),
            (
                "[ . - :a - :b~ ]",
                &[":c", ":ab", "1", "\"a\"", "_:a"],
                &[":a", ":b", ":bc"],
            ),
            (
                "[ . - \"a\" - \"b\"~ ]",
                &["\"c\"", "\"ab\"", ":a", "1"],
                &["\"a\"", "\"b\"", "\"bc\""],
            ),
        ]);
    }

    // "l matches st per the basic filtering scheme defined in [rfc4647] section 3.3.1"
    #[test]
    fn a_range_of_languages_is_a_basic_range() {
        check(&[
            (
                "[ @en ]",
                &["\"a\"@en", "\"a\"@EN"],
                &["\"a\"@en-GB", "\"a\"", "\"a\"@fr", ":en"],
            ),
            (
                "[ @en-GB ]",
                &["\"a\"@en-GB", "\"a\"@en-gb"],
                &["\"a\"@en", "\"a\"@en-US"],
            ),
            (
                "[ @en~ ]",
                &["\"a\"@en", "\"a\"@en-GB", "\"a\"@EN-gb-oed"],
                &["\"a\"@eng", "\"a\"@fr", "\"a\""],
            ),
            (
                "[ @en-GB~ ]",
                &["\"a\"@en-GB", "\"a\"@en-GB-oed"],
                &["\"a\"@en", "\"a\"@en-US", "\"a\"@en-Latn-GB"],
            ),
            (
                "[ @en~ - @en-GB ]",
                &["\"a\"@en", "\"a\"@en-US", "\"a\"@en-GB-oed"],
                &["\"a\"@en-GB", "\"a\"@fr"],
            ),
            (
                "[ @en~ - @en-GB~ ]",
                &["\"a\"@en", "\"a\"@en-US"],
                &["\"a\"@en-GB", "\"a\"@en-GB-oed"],
            ),
            ("[ @~ ]", &["\"a\"@en", "\"a\"@fr-be-fbcl"], &["\"a\"", ":en", "1"]),
            (
                "[ @~ - @en ]",
                &["\"a\"@fr", "\"a\"@en-GB"],
                &["\"a\"@en", "\"a\"", ":en"],
            ),
            (
                "[ . - @en ]",
                &["\"a\"@fr", "\"a\"@en-GB", "\"a\"", ":en"],
                &["\"a\"@en"],
            ),
            (
                "[ . - @en~ ]",
                &["\"a\"@fr", "\"a\"", ":en"],
                &["\"a\"@en", "\"a\"@en-GB"],
            ),
        ]);
    }

    #[test]
    fn all_parts_of_a_rule_have_to_hold() {
        check(&[
            (
                "LITERAL MINLENGTH 2 MAXLENGTH 3",
                &["\"ab\"", "123"],
                &["\"a\"", "\"abcd\"", ":a", "<a:b>"],
            ),
            (
                "xsd:integer MININCLUSIVE 1 MAXEXCLUSIVE 10",
                &["1", "9"],
                &["0", "10", "1.5", "\"5\"^^xsd:int"],
            ),
            (
                "IRI /example/ MINLENGTH 20",
                &[":abcd"],
                &[":a", "<http://b.net/12345678901>"],
            ),
            ("[ 1 2 \"a\"~ ] MAXLENGTH 1", &["1", "2", "\"a\""], &["\"ab\"", "3"]),
        ]);
    }
}
