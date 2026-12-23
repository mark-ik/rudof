use crate::rdf::instances::{is_shape_and_class, superclasses};
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ApplyRdfParser;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, NeighsRDF, RDFError};
use std::collections::HashSet;

/// Parses the conditions of a shape.
pub(crate) fn conditions<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Vec<Object>> {
    ApplyRdfParser::new(|rdf: &mut RDF| {
        let shape = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        conditions_of(rdf, &shape)
    })
}

/// The conditions of a shape or a rule, sorted: the values of `sh:condition`, and the superclasses
/// of each value that is both a node shape and a class, if they are both too.
pub(crate) fn conditions_of<RDF: NeighsRDF>(rdf: &RDF, node: &RDF::Term) -> Result<Vec<Object>, RDFError> {
    let values = rdf.objects_for(node, &ShaclVocab::sh_condition().into())?;
    let mut inherited = HashSet::new();
    for value in &values {
        if is_shape_and_class(rdf, value, [ShaclVocab::sh_node_shape()])? {
            inherited.extend(superclasses(rdf, value)?);
        }
    }
    let mut conditions = values.iter().map(RDF::term_as_object).collect::<Result<Vec<_>, _>>()?;
    for class in inherited.difference(&values) {
        if is_shape_and_class(rdf, class, [ShaclVocab::sh_node_shape()])? {
            conditions.push(RDF::term_as_object(class)?);
        }
    }
    conditions.sort_by_key(ToString::to_string);
    Ok(conditions)
}
