//! The parameters of the constraint components of SHACL, which make their subject a shape.

use rudof_iri::IriS;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;

pub(crate) fn parameters() -> impl Iterator<Item = IriS> {
    [
        ShaclVocab::sh_class,
        ShaclVocab::sh_datatype,
        ShaclVocab::sh_node_kind,
        ShaclVocab::sh_min_count,
        ShaclVocab::sh_max_count,
        ShaclVocab::sh_min_exclusive,
        ShaclVocab::sh_min_inclusive,
        ShaclVocab::sh_max_exclusive,
        ShaclVocab::sh_max_inclusive,
        ShaclVocab::sh_min_length,
        ShaclVocab::sh_max_length,
        ShaclVocab::sh_pattern,
        ShaclVocab::sh_flags,
        ShaclVocab::sh_single_line,
        ShaclVocab::sh_language_in,
        ShaclVocab::sh_unique_lang,
        ShaclVocab::sh_member_shape,
        ShaclVocab::sh_min_list_length,
        ShaclVocab::sh_max_list_length,
        ShaclVocab::sh_unique_members,
        ShaclVocab::sh_equals,
        ShaclVocab::sh_disjoint,
        ShaclVocab::sh_subset_of,
        ShaclVocab::sh_less_than,
        ShaclVocab::sh_less_than_or_equals,
        ShaclVocab::sh_not,
        ShaclVocab::sh_and,
        ShaclVocab::sh_or,
        ShaclVocab::sh_xone,
        ShaclVocab::sh_node,
        ShaclVocab::sh_property,
        ShaclVocab::sh_some_value,
        ShaclVocab::sh_qualified_value_shape,
        ShaclVocab::sh_qualified_min_count,
        ShaclVocab::sh_qualified_max_count,
        ShaclVocab::sh_qualified_value_shapes_disjoint,
        ShaclVocab::sh_reifier_shape,
        ShaclVocab::sh_reification_required,
        ShaclVocab::sh_closed,
        ShaclVocab::sh_ignored_properties,
        ShaclVocab::sh_has_value,
        ShaclVocab::sh_in,
        ShaclVocab::sh_root_class,
        ShaclVocab::sh_unique_values_for,
        ShaclVocab::sh_sparql,
        ShaclVocab::sh_expression,
        ShaclVocab::sh_node_by_expression,
    ]
    .into_iter()
    .map(|parameter: fn() -> IriS| parameter())
}

/// The parameters that a node shape cannot have.
pub(crate) fn property_shape_parameters() -> [IriS; 6] {
    [
        ShaclVocab::sh_min_count(),
        ShaclVocab::sh_max_count(),
        ShaclVocab::sh_unique_lang(),
        ShaclVocab::sh_less_than(),
        ShaclVocab::sh_less_than_or_equals(),
        ShaclVocab::sh_qualified_value_shape(),
    ]
}

#[cfg(test)]
mod tests {
    use super::parameters;
    use crate::ast::ASTSchema;
    use crate::rdf::ShaclParser;
    use rudof_iri::IriS;
    use rudof_rdf::rdf_core::RDFFormat;
    use rudof_rdf::rdf_core::term::Object;
    use rudof_rdf::rdf_core::vocabs::ShaclVocab;
    use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};

    fn parse(shapes: &str) -> ASTSchema {
        let shapes = format!(
            "prefix : <http://example.org/>
             prefix sh: <http://www.w3.org/ns/shacl#>
             prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#>
             {shapes}"
        );
        let graph = OxigraphInMemory::from_str(&shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap();
        ShaclParser::new(graph).parse().unwrap()
    }

    fn has_shape(shapes: &str, name: &str) -> bool {
        let id = Object::iri(IriS::new_unchecked(&format!("http://example.org/{name}")));
        parse(shapes).get_shape(&id).is_some()
    }

    /// A value that `parameter` can have.
    fn a_value_of(parameter: &IriS) -> &'static str {
        match parameter.as_str() {
            ShaclVocab::SH_NODE_KIND => "sh:IRI",
            ShaclVocab::SH_PATTERN | ShaclVocab::SH_FLAGS => "\"i\"",
            ShaclVocab::SH_SPARQL => "[ sh:select \"SELECT $this { }\" ]",
            ShaclVocab::SH_CLOSED
            | ShaclVocab::SH_SINGLE_LINE
            | ShaclVocab::SH_UNIQUE_LANG
            | ShaclVocab::SH_UNIQUE_MEMBERS
            | ShaclVocab::SH_QUALIFIED_VALUE_SHAPES_DISJOINT
            | ShaclVocab::SH_REIFICATION_REQUIRED => "true",
            ShaclVocab::SH_AND
            | ShaclVocab::SH_OR
            | ShaclVocab::SH_XONE
            | ShaclVocab::SH_IN
            | ShaclVocab::SH_LANGUAGE_IN
            | ShaclVocab::SH_IGNORED_PROPERTIES => "()",
            parameter
                if ["Count", "Length", "clusive"]
                    .iter()
                    .any(|end| parameter.ends_with(end)) =>
            {
                "1"
            },
            ShaclVocab::SH_PROPERTY => "[ sh:path :q ]",
            _ => ":o",
        }
    }

    #[test]
    fn the_subject_of_any_parameter_is_a_shape() {
        for parameter in parameters() {
            let value = a_value_of(&parameter);
            assert!(
                has_shape(&format!(":s sh:path :p ; <{parameter}> {value} ."), "s"),
                "{parameter}"
            );
        }
        assert!(!has_shape(":s sh:path :p ; :q 1 .", "s"));
    }

    #[test]
    fn an_instance_of_a_subclass_of_a_class_of_shapes_is_a_shape() {
        for class in ["sh:NodeShape", "sh:ShapeClass", "sh:Shape"] {
            let shapes = format!(":s a :Mine . :Mine rdfs:subClassOf :Base . :Base rdfs:subClassOf {class} .");
            assert!(has_shape(&shapes, "s"), "{class}");
            assert!(!has_shape(&shapes, "Mine"), "{class}");
        }
        assert!(has_shape(
            ":s a :Mine ; sh:path :p . :Mine rdfs:subClassOf sh:PropertyShape .",
            "s"
        ));
    }
}
