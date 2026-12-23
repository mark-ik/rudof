use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, one_value, overrides_of};
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ApplyRdfParser, ParseBudget};
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_bool;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

/// Parses the constraints that the values of `sh:reifierShape` declare, each with the value of
/// `sh:reificationRequired`.
pub(crate) fn reifier_shape<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    ApplyRdfParser::new(move |rdf: &mut RDF| {
        let owner = rdf.get_focus().cloned().ok_or(RDFError::NoFocusNodeError)?;
        let required = one_value(rdf, &ShaclVocab::sh_reification_required())?;
        let reification_required = match &required {
            Some(value) => term_to_bool::<RDF>(value)?,
            None => false,
        };
        let mut constraints = Vec::new();
        for shape in rdf.objects_for(&owner, &ShaclVocab::sh_reifier_shape().into())? {
            let component = ASTComponent::ReifierShape {
                shape: RDF::term_as_object(&shape)?,
                reification_required,
            };
            let mut triples = vec![(ShaclVocab::sh_reifier_shape(), shape)];
            triples.extend(
                required
                    .iter()
                    .map(|value| (ShaclVocab::sh_reification_required(), value.clone())),
            );
            constraints.push((component, overrides_of(rdf, &owner, triples, &budget)?));
        }
        Ok(constraints)
    })
}
