use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, add_declarations, one_value_as, overrides_of};
use crate::rdf::parsers::non_shape::message;
use crate::rdf::parsers::prefixes::prefixes_of;
use crate::types::Overrides;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{
    ParseBudget, SingleBoolPropertyParser, ValuesPropertyParser,
};
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_string;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::marker::PhantomData;
use std::sync::Arc;

struct BasicSparqlConstraintParser<RDF>(Arc<ParseBudget>, PhantomData<RDF>);

impl<RDF: FocusRDF> RDFNodeParse<RDF> for BasicSparqlConstraintParser<RDF> {
    type Output = Vec<Constraint>;

    fn parse_focused(&self, rdf: &mut RDF) -> Result<Self::Output, RDFError> {
        let fshape = rdf.get_focus().ok_or(RDFError::NoFocusNodeError)?.clone();

        let constraint_nodes = ValuesPropertyParser::new(ShaclVocab::sh_sparql()).parse_focused(rdf)?;

        let mut result = Vec::new();

        for node in constraint_nodes {
            rdf.set_focus(&node);

            let select = query_at(rdf, &ShaclVocab::sh_select())?;

            let message = message().parse_focused(rdf)?;

            let deactivated = SingleBoolPropertyParser::new(ShaclVocab::sh_deactivated())
                .optional()
                .parse_focused(rdf)?;

            let mut overrides = Overrides::default();
            add_declarations(rdf, &node, &self.0, &mut overrides)?;
            // The component holds these two, as its messages can name variables of the query
            overrides.message = None;
            if deactivated.is_some() {
                overrides.deactivated.clear();
            }
            // The severity of the constraint itself comes before one on a reifier
            if let Some(reified) = overrides_of(rdf, &fshape, [(ShaclVocab::sh_sparql(), node.clone())], &self.0)? {
                overrides.severity = overrides.severity.or(reified.severity);
                overrides.message = reified.message;
                overrides.deactivated.extend(reified.deactivated);
            }

            let component = ASTComponent::BasicSparql {
                source: RDF::term_as_object(&node)?,
                prefixes: Some(prefixes_of(rdf, &node)?).filter(|prefixes| !prefixes.is_empty()),
                deactivated,
                select,
                message,
            };
            result.push((component, Some(overrides).filter(|o| *o != Overrides::default())));
        }

        rdf.set_focus(&fshape);
        Ok(result)
    }
}

/// The one query that the focus node holds with `property`.
pub(super) fn query_at<RDF: FocusRDF>(rdf: &RDF, property: &IriS) -> Result<String, RDFError> {
    one_value_as(rdf, property, term_to_string::<RDF>)?.ok_or_else(|| RDFError::NoValuesPredicateError {
        node: rdf.get_focus().map(ToString::to_string).unwrap_or_default(),
        pred: property.to_string(),
    })
}

pub(crate) fn basic_sparql<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    BasicSparqlConstraintParser(budget, PhantomData)
}
