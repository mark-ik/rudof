use crate::rdf::instances::is_instance;
use crate::types::TypeProperties;
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::{RdfsVocab, ShaclVocab};
use rudof_rdf::rdf_core::{Any, NeighsRDF, RDFError};
use std::collections::HashSet;

/// Reads the properties that the shapes graph declares for its classes and shapes, if a shape has
/// `sh:closed sh:ByTypes`.
pub(crate) fn type_properties<RDF: NeighsRDF>(rdf: &RDF) -> Result<TypeProperties, RDFError> {
    let mut types = TypeProperties::default();
    let by_types: RDF::Term = ShaclVocab::sh_by_types().into();
    let closed: RDF::IRI = ShaclVocab::sh_closed().into();
    if rdf.subjects_for(&closed, &by_types)?.is_empty() {
        return Ok(types);
    }

    let path: RDF::IRI = ShaclVocab::sh_path().into();
    for (shape, property_shape) in pairs(rdf, &ShaclVocab::sh_property().into())? {
        for path in rdf.objects_for(&property_shape, &path)? {
            if let Object::Iri(property) = RDF::term_as_object(&path)? {
                types.node(RDF::term_as_object(&shape)?).properties.push(property);
            }
        }
    }

    let subclass_of: RDF::IRI = RdfsVocab::rdfs_subclass_of_str().into();
    let target_class: RDF::IRI = ShaclVocab::sh_target_class().into();
    let class_types = [RdfsVocab::rdfs_class().into(), ShaclVocab::sh_shape_class().into()];
    let subclasses = pairs(rdf, &subclass_of)?.into_iter().map(|(class, _)| class);
    let targets = pairs(rdf, &target_class)?.into_iter().map(|(_, class)| class);
    for class in subclasses.chain(targets).collect::<HashSet<_>>() {
        if is_instance(rdf, &class, &class_types)? {
            let node = types.node(RDF::term_as_object(&class)?);
            node.is_class = true;
            node.superclasses = objects::<RDF>(rdf.objects_for(&class, &subclass_of)?)?;
            node.shapes = objects::<RDF>(rdf.subjects_for(&target_class, &class)?)?;
        }
    }

    let node: RDF::IRI = ShaclVocab::sh_node().into();
    let shape_types = [ShaclVocab::sh_node_shape().into(), ShaclVocab::sh_shape_class().into()];
    for (shape, other) in pairs(rdf, &node)? {
        if is_instance(rdf, &shape, &shape_types)? {
            types
                .node(RDF::term_as_object(&shape)?)
                .shapes
                .push(RDF::term_as_object(&other)?);
        }
    }
    Ok(types)
}

/// The subject and the object of each triple with `predicate`.
fn pairs<RDF: NeighsRDF>(rdf: &RDF, predicate: &RDF::IRI) -> Result<Vec<(RDF::Term, RDF::Term)>, RDFError> {
    let triples = rdf
        .triples_matching(&Any, predicate, &Any)
        .map_err(|e| RDFError::DefaultError {
            msg: format!("The triples with {predicate} cannot be read: {e}"),
        })?;
    Ok(triples
        .map(|triple| {
            let (subject, _, object) = triple.into_components();
            (subject.into(), object)
        })
        .collect())
}

fn objects<RDF: NeighsRDF>(terms: HashSet<RDF::Term>) -> Result<Vec<Object>, RDFError> {
    terms.iter().map(RDF::term_as_object).collect()
}
