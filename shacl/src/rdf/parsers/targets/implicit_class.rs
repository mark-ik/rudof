use crate::ast::ASTTarget;
use crate::rdf::instances::is_shape_and_class;
use crate::types::Target;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ApplyRdfParser;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};

/// Parses the target of a shape that is also a class: its instances. Such a shape has to be an IRI.
pub(crate) fn targets_implicit_class<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Vec<ASTTarget>> {
    ApplyRdfParser::new(|rdf: &mut RDF| {
        let shape = rdf.get_focus().ok_or(RDFError::NoFocusNodeError)?;
        let types = [ShaclVocab::sh_node_shape(), ShaclVocab::sh_property_shape()];
        if !is_shape_and_class(rdf, shape, types)? {
            return Ok(Vec::new());
        }
        Ok(vec![match RDF::term_as_object(shape)? {
            class @ Object::Iri(_) => Target::ImplicitClass(class),
            other => Target::WrongImplicitClass(other),
        }])
    })
}
