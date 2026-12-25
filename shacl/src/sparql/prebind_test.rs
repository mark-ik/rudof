use super::PreboundQuery;
use crate::types::Functions;
use crate::validator::ShaclEdition;
use oxrdf::{BlankNode, Literal, Term, Variable};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::SHACLPath;
use spargebra::algebra::GraphPattern;
use spargebra::{Query, SparqlParser};

/// The query of a constraint component with the parameter `lang`.
fn constraint(query: &str, path: Option<&SHACLPath>) -> Result<PreboundQuery, String> {
    let ask = query.starts_with("ASK");
    PreboundQuery::of_constraint(query, ask, &["lang"], path, &Functions::new()).map_err(|e| e.to_string())
}

/// The editions that accept `query`.
fn accepted(query: &str) -> Vec<String> {
    [ShaclEdition::V1_0, ShaclEdition::V1_2]
        .into_iter()
        .filter(|edition| constraint(query, None).is_ok_and(|query| query.check_edition(*edition).is_ok()))
        .map(|edition| edition.to_string())
        .collect()
}

#[test]
fn a_query_projects_the_focus_node() {
    assert!(accepted("SELECT * WHERE { [] <urn:p> <urn:o> }").is_empty());
    assert!(accepted("SELECT ?value WHERE { $this <urn:p> ?value }").is_empty());
    assert_eq!(accepted("SELECT * WHERE { $this <urn:p> <urn:o> }"), ["1.0", "1.2"]);
    assert_eq!(accepted("ASK { FILTER(isLiteral($value)) }"), ["1.0", "1.2"]);
}

#[test]
fn only_shacl_1_0_excludes_values_and_a_subquery_that_hides_a_variable() {
    for query in [
        "SELECT $this ?v WHERE { VALUES ?v { 1 } $this <urn:p> ?v }",
        "SELECT $this ?v WHERE { $this <urn:p> ?v { SELECT ?v WHERE { $this <urn:p> ?v } } }",
        // SHACL 1.2 does not pre-bind this variable
        "SELECT $this WHERE { $this <urn:p> ?v BIND(?v AS ?currentShape) }",
    ] {
        assert_eq!(accepted(query), ["1.2"], "{query}");
    }
    assert_eq!(
        accepted("SELECT $this WHERE { { SELECT $this $lang WHERE { $this <urn:p> $lang } } }"),
        ["1.0", "1.2"]
    );
}

#[test]
fn both_editions_refuse_to_rebind_a_variable() {
    for query in [
        "SELECT $this WHERE { VALUES $this { <urn:a> } }",
        "SELECT $this WHERE { VALUES (?v $lang) { (1 'en') } $this <urn:p> ?v }",
        "SELECT $this WHERE { $this <urn:p> ?v BIND(?v AS $lang) }",
        "SELECT $this WHERE { $this <urn:p> ?v FILTER EXISTS { BIND(?v AS $lang) } }",
        "SELECT $this WHERE { $this <urn:p> ?v MINUS { $this <urn:p> 1 } }",
        "SELECT $this WHERE { SERVICE <urn:s> { $this <urn:p> ?v } }",
    ] {
        assert!(accepted(query).is_empty(), "{query}");
    }
}

#[test]
fn the_path_variable_is_a_predicate() {
    for query in [
        "SELECT $this WHERE { $this ?p $PATH }",
        "SELECT $this WHERE { $this $PATH ?v FILTER(BOUND($PATH)) }",
        "SELECT $this WHERE { $this $PATH ?v GRAPH $PATH { ?v ?p ?o } }",
        "SELECT $this WHERE { ?r ?p <<( $PATH <urn:p> $this )>> }",
    ] {
        let error = constraint(query, None).unwrap_err();
        assert!(error.contains("the predicate of a triple pattern"), "{query}: {error}");
    }

    let iri = |iri: &str| SHACLPath::iri(IriS::new_unchecked(iri));
    let (predicate, sequence) = (iri("urn:q"), SHACLPath::sequence(vec![iri("urn:q"), iri("urn:r")]));
    let text = |query: &str, path| constraint(query, path).map(|query| query.query.to_string());
    let query = "SELECT * WHERE { $this $PATH ?v }";
    // A node shape has no path, so the variable remains
    assert!(text(query, None).unwrap().contains("?PATH ?v"));
    assert!(text(query, Some(&predicate)).unwrap().contains("<urn:q> ?v"));
    assert!(text(query, Some(&sequence)).unwrap().contains("(<urn:q> / <urn:r>) ?v"));

    let query = "SELECT $this WHERE { ?r ?p <<( $this $PATH ?v )>> }";
    assert!(text(query, Some(&predicate)).unwrap().contains("<urn:q> ?v )>>"));
    let error = text(query, Some(&sequence)).unwrap_err();
    assert!(error.contains("a triple term"), "{error}");
}

#[test]
fn a_node_expression_projects_one_variable() {
    let parse = |query| PreboundQuery::of_expression(query, &Functions::new()).map_err(|e| e.to_string());
    assert!(parse("SELECT ?v WHERE { VALUES ?v { 1 } }").is_ok());
    for query in ["SELECT ?v ?w WHERE { ?v <urn:p> ?w }", "SELECT * WHERE {}"] {
        let error = parse(query).unwrap_err();
        assert!(error.contains("one variable"), "{query}: {error}");
    }
    assert!(parse("ASK {}").unwrap_err().contains("expected a SELECT query"));
}

#[test]
fn a_query_is_only_restricted_if_it_has_a_pre_bound_variable() {
    let query = "SELECT ?v WHERE { VALUES ?v { 1 } MINUS { ?v <urn:p> ?w } }";
    let query = PreboundQuery::of_expression(query, &Functions::new()).unwrap();
    assert!(query.bind(&[]).is_ok());
    let error = query.bind(&[("this", Literal::from(1).into())]).err().unwrap();
    assert!(error.to_string().contains("MINUS"), "{error}");
}

#[test]
fn the_variable_that_names_a_blank_node_stays_hidden() {
    let query = "SELECT * WHERE {
        $this <urn:p>+ _:v . _:v <urn:q> <<( _:v <urn:r> _:w )>> .
        BIND(false AS ?__rudof_shacl_match_0)
    }";
    let query = constraint(query, None).unwrap();
    let (bound, functions) = query.bind(&[("this", Literal::from(1).into())]).unwrap();
    assert!(functions.is_empty());
    // A store that only takes text has to read the same query
    let text = bound.to_string();
    let Ok(Query::Select {
        pattern: GraphPattern::Project { variables, .. },
        ..
    }) = SparqlParser::new().parse_query(&text)
    else {
        panic!("{text}");
    };
    let names: Vec<_> = variables.iter().map(Variable::as_str).collect();
    assert_eq!(names, ["this", "__rudof_shacl_match_0"]);
    assert_eq!(text.matches("?__rudof_shacl_match_1").count(), 3, "{text}");
    assert_eq!(text.matches("?__rudof_shacl_match_2").count(), 1, "{text}");
}

#[test]
fn a_term_without_a_text_is_the_value_of_a_function() {
    let query = constraint("SELECT $this WHERE { $this <urn:p> $lang }", None).unwrap();
    let focus = Term::from(BlankNode::new_unchecked("focus"));
    let (_, functions) = query
        .bind(&[("this", focus.clone()), ("other", focus.clone())])
        .unwrap();
    let [(_, function)] = functions.as_slice() else {
        panic!("one function for the only variable that the query uses");
    };
    assert_eq!(function(&[]), Some(focus));
}
