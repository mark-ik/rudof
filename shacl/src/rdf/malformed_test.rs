//! A shape with a value that cannot be read, or with two values where one is allowed, is refused. If it
//! were read in part, data would conform that has not been checked.

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};

fn graph(shapes: &str) -> OxigraphInMemory {
    let shapes = format!(
        "prefix : <http://example.org/>
         prefix sh: <http://www.w3.org/ns/shacl#>
         prefix xsd: <http://www.w3.org/2001/XMLSchema#>
         prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
         {shapes}"
    );
    OxigraphInMemory::from_str(&shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap()
}

/// Reads and compiles the shapes, and gives the message if they are refused.
fn read(shapes: &str) -> Result<(), String> {
    let ast = ShaclParser::new(graph(shapes)).parse().map_err(|e| e.to_string())?;
    IRSchema::try_from(ast).map(drop).map_err(|e| e.to_string())
}

/// The message for a property shape with `constraint`.
fn refusal(constraint: &str) -> String {
    let shape = format!(":S a sh:PropertyShape ; sh:path :p ; {constraint} .");
    read(&shape).expect_err(constraint)
}

#[test]
fn some_parameters_have_one_value_at_most() {
    for (parameter, first, second) in [
        ("sh:datatype", "xsd:string", "xsd:integer"),
        ("sh:nodeKind", "sh:IRI", "sh:Literal"),
        ("sh:minCount", "1", "2"),
        ("sh:maxCount", "1", "2"),
        ("sh:minInclusive", "1", "2"),
        ("sh:minExclusive", "1", "2"),
        ("sh:maxInclusive", "1", "2"),
        ("sh:maxExclusive", "1", "2"),
        ("sh:minLength", "1", "2"),
        ("sh:maxLength", "1", "2"),
        ("sh:pattern", "\"a\"", "\"b\""),
        ("sh:pattern \"a\" ; sh:flags", "\"i\"", "\"s\""),
        ("sh:languageIn", "( \"en\" )", "( \"fr\" )"),
        ("sh:uniqueLang", "true", "false"),
        ("sh:in", "( 1 )", "( 2 )"),
        ("sh:qualifiedValueShape", "[ sh:class :C ]", "[ sh:class :D ]"),
        ("sh:qualifiedValueShape :Q ; sh:qualifiedMinCount", "1", "2"),
        ("sh:qualifiedValueShape :Q ; sh:qualifiedMaxCount", "1", "2"),
        (
            "sh:qualifiedValueShape :Q ; sh:qualifiedValueShapesDisjoint",
            "true",
            "false",
        ),
        ("sh:severity", "sh:Info", "sh:Warning"),
        ("sh:deactivated", "true", "false"),
        ("sh:path", ":p", ":q"),
    ] {
        read(&format!(":S sh:path :p ; {parameter} {first} .")).unwrap();
        let error = refusal(&format!("{parameter} {first}, {second}"));
        assert!(error.contains("one value"), "{parameter}: {error}");
        let name = parameter.rsplit("sh:").next().unwrap();
        assert!(error.contains(&format!("http://www.w3.org/ns/shacl#{name}")), "{error}");
    }
    read(":S sh:path :p ; sh:class :C, :D ; sh:hasValue 1, 2 ; sh:not [ sh:class :E ], [ sh:class :F ] .").unwrap();
}

#[test]
fn a_value_that_cannot_be_read_is_an_error() {
    for constraint in [
        "sh:datatype \"xsd:string\"",
        "sh:nodeKind :IRI",
        "sh:minCount \"1\"",
        "sh:maxCount -1",
        "sh:minInclusive :x",
        "sh:maxLength 1.5",
        "sh:pattern :x",
        "sh:languageIn ( \"en_US\" )",
        "sh:languageIn \"en\"",
        "sh:uniqueLang \"yes\"",
        "sh:in :x",
        "sh:severity \"high\"",
    ] {
        let error = refusal(constraint);
        let name = constraint["sh:".len()..].split(' ').next().unwrap();
        assert!(
            error.contains(&format!("http://www.w3.org/ns/shacl#{name}")),
            "{constraint}: {error}"
        );
        assert!(error.contains("http://example.org/S"), "{constraint}: {error}");
    }
    for constraint in [
        "sh:pattern \"a\" ; sh:flags :x",
        "sh:pattern \"(\"",
        "sh:qualifiedValueShape :Q ; sh:qualifiedMinCount \"1\"",
        "sh:qualifiedValueShape :Q ; sh:qualifiedMaxCount \"1\"",
        "sh:qualifiedValueShape :Q ; sh:qualifiedValueShapesDisjoint \"true\"",
        "sh:message :m",
        "sh:sparql [ sh:select :query ]",
        "sh:sparql [ sh:select \"SELECT $this {}\", \"SELECT ?this {}\" ]",
    ] {
        refusal(constraint);
    }
}

#[test]
fn a_list_has_one_member_at_each_of_its_nodes() {
    read(":S sh:path :p ; sh:in [ rdf:first 1 ; rdf:rest () ] .").unwrap();
    for list in [
        "[ rdf:first 1, 2 ; rdf:rest () ]",
        "[ rdf:first 1 ; rdf:rest (), ( 2 ) ]",
        "[ rdf:rest () ]",
    ] {
        refusal(&format!("sh:in {list}"));
    }
}

#[test]
fn some_parameters_need_a_path() {
    for constraint in [
        "sh:minCount 1",
        "sh:maxCount 1",
        "sh:uniqueLang true",
        "sh:lessThan :q",
        "sh:lessThanOrEquals :q",
        "sh:qualifiedValueShape :Q ; sh:qualifiedMinCount 1",
    ] {
        read(&format!(":S sh:path :p ; {constraint} .")).unwrap();
        let error = read(&format!(":S sh:targetNode :a ; {constraint} .")).unwrap_err();
        assert!(error.contains("sh:path"), "{constraint}: {error}");
    }
    let error = read(":S sh:property [ sh:class :C ] .").unwrap_err();
    assert!(error.contains("sh:path"), "{error}");
}

#[test]
fn a_boolean_with_another_lexical_form_is_well_formed() {
    for parameter in [
        "sh:uniqueLang",
        "sh:uniqueMembers",
        "sh:singleLine",
        "sh:closed",
        "sh:reifierShape :R ; sh:reificationRequired",
        "sh:qualifiedValueShape :Q ; sh:qualifiedValueShapesDisjoint",
    ] {
        read(&format!(":S sh:path :p ; {parameter} \"1\"^^xsd:boolean .")).unwrap();
        refusal(&format!("{parameter} \"yes\"^^xsd:boolean"));
        refusal(&format!("{parameter} 1"));
    }
}
