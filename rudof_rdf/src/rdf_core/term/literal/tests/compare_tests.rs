use crate::rdf_core::term::literal::ConcreteLiteral;
use oxrdf::{BaseDirection, Literal, NamedNode};
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// A literal as a graph holds it. `datatype` is the local name of an XSD datatype.
fn literal(lexical_form: &str, datatype: &str) -> ConcreteLiteral {
    let datatype = NamedNode::new_unchecked(format!("http://www.w3.org/2001/XMLSchema#{datatype}"));
    Literal::new_typed_literal(lexical_form, datatype).try_into().unwrap()
}

/// Compares both ways round, which has to agree.
fn compare(a: &ConcreteLiteral, b: &ConcreteLiteral) -> Option<Ordering> {
    let order = a.compare_values(b);
    assert_eq!(b.compare_values(a), order.map(Ordering::reverse), "{a} and {b}");
    order
}

#[test]
fn literals_of_a_datatype_are_ordered_by_value() {
    for (datatype, less, greater) in [
        ("integer", "9", "10"),
        ("integer", "-10", "+9"),
        ("integer", "0", "100000000000000000000000000000000000000"),
        ("integer", "0", "1000000000000000000000000000000000000000000"),
        ("integer", "-1000000000000000000000000000000000000000000", "0"),
        ("decimal", "1.5", "1000000000000000000000000000000000000000000.5"),
        ("int", "9", "10"),
        ("unsignedByte", "9", "10"),
        ("decimal", "9.5", "10.05"),
        ("float", "9", "1e30"),
        ("double", "-INF", "1e300"),
        ("double", "1e300", "INF"),
        ("boolean", "0", "true"),
        ("string", "B", "a"),
        ("dateTime", "2026-01-01T12:00:00Z", "2026-01-01T09:00:00-05:00"),
        ("dateTimeStamp", "2026-01-01T12:00:00Z", "2026-01-01T09:00:00-05:00"),
        ("date", "0999-12-31", "12026-01-01"),
        ("time", "12:00:00Z", "09:00:00-05:00"),
        ("gYear", "-0002", "-0001"),
        ("gYearMonth", "2026-02", "2026-10"),
        ("gMonth", "--02", "--10"),
        ("gMonthDay", "--02-03", "--10-01"),
        ("gDay", "---02", "---10"),
        ("duration", "P9D", "P10D"),
        ("yearMonthDuration", "P11M", "P1Y"),
        ("dayTimeDuration", "PT9H", "PT10H"),
    ] {
        let (less, greater) = (literal(less, datatype), literal(greater, datatype));
        assert_eq!(compare(&less, &greater), Some(Less), "{less} and {greater}");
        assert_eq!(compare(&less, &less), Some(Equal), "{less}");
    }
}

#[test]
fn numbers_of_different_datatypes_are_compared_after_promotion() {
    for (a, b, order) in [
        (("1", "integer"), ("01.0", "decimal"), Some(Equal)),
        (("9", "int"), ("10", "integer"), Some(Less)),
        (("0.1", "decimal"), ("0.1", "double"), Some(Equal)),
        (("0.1", "decimal"), ("0.1", "float"), Some(Equal)),
        (("0.1", "float"), ("0.1", "double"), Some(Greater)),
        (("16777217", "integer"), ("16777216", "float"), Some(Equal)),
        (("16777217", "integer"), ("16777216", "double"), Some(Greater)),
        (("5", "integer"), ("INF", "double"), Some(Less)),
        (("5", "integer"), ("NaN", "double"), None),
        (("NaN", "float"), ("NaN", "float"), None),
        (("P1Y", "yearMonthDuration"), ("P12M", "duration"), Some(Equal)),
        (("P1Y", "yearMonthDuration"), ("P400D", "dayTimeDuration"), Some(Less)),
    ] {
        let (a, b) = (literal(a.0, a.1), literal(b.0, b.1));
        assert_eq!(compare(&a, &b), order, "{a} and {b}");
    }
}

#[test]
fn values_without_an_order_are_not_comparable() {
    for (a, b) in [
        (("5", "integer"), ("5", "string")),
        (("true", "boolean"), ("1", "integer")),
        (("2026-01-01", "date"), ("2026-01-01T00:00:00", "dateTime")),
        // With and without a timezone, less than 14 hours apart
        (
            ("2026-01-01T12:00:00", "dateTime"),
            ("2026-01-01T12:00:00Z", "dateTime"),
        ),
        (("P1M", "duration"), ("P30D", "duration")),
        // Ill-typed literals and unknown datatypes
        (("five", "integer"), ("five", "integer")),
        (("inf", "double"), ("INF", "double")),
        (("2026-13-01", "date"), ("2026-13-01", "date")),
        (("a", "anyURI"), ("a", "anyURI")),
    ] {
        let (a, b) = (literal(a.0, a.1), literal(b.0, b.1));
        assert_eq!(compare(&a, &b), None, "{a} and {b}");
    }
}

#[test]
fn dates_times_and_durations_have_the_lexical_forms_of_xsd() {
    for (datatype, right, wrong) in [
        ("date", "2026-02-28Z", "2026-02-30"),
        ("time", "24:00:00", "12:00"),
        ("dateTimeStamp", "2026-01-01T12:00:00Z", "2026-01-01T12:00:00"),
        ("gYear", "-0044", "26"),
        ("gYearMonth", "2026-12", "2026-13"),
        ("gMonth", "--12", "12"),
        ("gMonthDay", "--02-29", "--02-30"),
        ("gDay", "---31", "---32"),
        ("duration", "-P1Y2M3DT4H5M6.7S", "P"),
        ("yearMonthDuration", "P1Y", "P1D"),
        ("dayTimeDuration", "P1D", "P1Y"),
    ] {
        assert!(
            !literal(right, datatype).is_ill_formed_time(),
            "{right} is an xsd:{datatype}"
        );
        assert!(
            literal(wrong, datatype).is_ill_formed_time(),
            "{wrong} is no xsd:{datatype}"
        );
    }
    assert!(!literal("P", "string").is_ill_formed_time());
}

#[test]
fn strings_are_comparable_within_a_language_and_a_direction() {
    let tagged = |text: &str, lang: &str| -> ConcreteLiteral {
        Literal::new_language_tagged_literal(text, lang)
            .unwrap()
            .try_into()
            .unwrap()
    };
    let directed = |text: &str| -> ConcreteLiteral {
        Literal::new_directional_language_tagged_literal(text, "en", BaseDirection::Ltr)
            .unwrap()
            .try_into()
            .unwrap()
    };
    assert_eq!(compare(&tagged("a", "en"), &tagged("b", "EN")), Some(Less));
    assert_eq!(compare(&directed("a"), &directed("b")), Some(Less));
    assert_eq!(compare(&tagged("a", "en"), &tagged("b", "de")), None);
    assert_eq!(compare(&tagged("a", "en"), &literal("b", "string")), None);
    assert_eq!(compare(&tagged("a", "en"), &directed("b")), None);
}
