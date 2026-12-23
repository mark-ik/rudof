use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::one_value_as;
use crate::rdf::parsers::utils::term_is_true;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ApplyRdfParser;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_int;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError, SHACLPath};
use std::marker::PhantomData;

/// This parser gets the siblings of a focus node
/// Siblings are the other qualified value shapes that share the same parent(s)
/// The defnition in the spec is: https://www.w3.org/TR/shacl12-core/#dfn-sibling-shapes
/// "Let Q be a shape in shapes graph G that declares a qualified cardinality constraint
/// (by having values for sh:qualifiedValueShape and at least one of sh:qualifiedMinCount
/// or sh:qualifiedMaxCount).
/// Let ps be the set of shapes in G that have Q as a value of sh:property.
/// If Q has true as a value for sh:qualifiedValueShapesDisjoint then the set of sibling
/// shapes for Q is defined as the set of all values of the SPARQL property path
/// sh:property/sh:qualifiedValueShape for any shape in ps minus the value of
/// sh:qualifiedValueShape of Q itself. The set of sibling shapes is empty otherwise."
struct QualifiedValueShapeSiblings<RDF: FocusRDF> {
    _marker: PhantomData<RDF>,
    property_qualified_value_shape_path: SHACLPath,
}

impl<RDF: FocusRDF> RDFNodeParse<RDF> for QualifiedValueShapeSiblings<RDF> {
    type Output = Vec<Object>;

    fn parse_focused(&self, rdf: &mut RDF) -> Result<Self::Output, RDFError> {
        match rdf.get_focus() {
            None => Err(RDFError::NoFocusNodeError),
            Some(focus) => {
                let mut siblings = Vec::new();
                let maybe_disjoint = rdf.object_for(focus, &ShaclVocab::sh_qualified_value_shapes_disjoint().into())?;
                if let Some(Object::Literal(ConcreteLiteral::BooleanLiteral(true))) = maybe_disjoint {
                    let qvs = rdf.objects_for(focus, &ShaclVocab::sh_qualified_value_shape().into())?;
                    if !qvs.is_empty() {
                        let ps = rdf.subjects_for(&ShaclVocab::sh_property().into(), focus)?;
                        for property_parent in ps {
                            let candidate_siblings = rdf
                                .objects_for_shacl_path(&property_parent, &self.property_qualified_value_shape_path)?;
                            for sibling in candidate_siblings {
                                if !qvs.contains(&sibling) {
                                    let sibling_node = RDF::term_as_object(&sibling)?;
                                    siblings.push(sibling_node);
                                }
                            }
                        }
                    }
                }
                Ok(siblings)
            },
        }
    }
}

pub(crate) fn qualified_value_shape<RDF: FocusRDF>() -> impl RDFNodeParse<RDF, Output = Vec<ASTComponent>> {
    let siblings = qualified_value_shape_siblings();
    ApplyRdfParser::new(move |rdf: &mut RDF| {
        let Some(shape) = one_value_as(rdf, &ShaclVocab::sh_qualified_value_shape(), RDF::term_as_object)? else {
            return Ok(Vec::new());
        };
        let count = |parameter| one_value_as(rdf, &parameter, term_to_int::<RDF>);
        let disjoint = ShaclVocab::sh_qualified_value_shapes_disjoint();
        Ok(vec![ASTComponent::QualifiedValueShape {
            shape,
            q_min_count: count(ShaclVocab::sh_qualified_min_count())?,
            q_max_count: count(ShaclVocab::sh_qualified_max_count())?,
            disjoint: one_value_as(rdf, &disjoint, term_is_true::<RDF>)?,
            siblings: siblings.parse_focused(rdf)?,
        }])
    })
}

fn qualified_value_shape_siblings<RDF: FocusRDF>() -> QualifiedValueShapeSiblings<RDF> {
    QualifiedValueShapeSiblings {
        _marker: PhantomData,
        property_qualified_value_shape_path: SHACLPath::sequence(vec![
            SHACLPath::iri(ShaclVocab::sh_property()),
            SHACLPath::iri(ShaclVocab::sh_qualified_value_shape()),
        ]),
    }
}
