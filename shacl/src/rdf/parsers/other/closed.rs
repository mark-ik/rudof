use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::one_value;
use crate::rdf::parsers::utils::{iris_of, list_with_budget};
use crate::types::ClosedValue;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{ApplyRdfParser, ParseBudget};
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_bool;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn closed<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<ASTComponent>> {
    ApplyRdfParser::new(move |rdf: &mut RDF| {
        let Some(value) = one_value(rdf, &ShaclVocab::sh_closed())? else {
            return Ok(Vec::new());
        };
        let by_types: RDF::Term = ShaclVocab::sh_by_types().into();
        let closed = if value == by_types {
            ClosedValue::ByTypes
        } else if term_to_bool::<RDF>(&value)? {
            ClosedValue::True
        } else {
            ClosedValue::False
        };
        Ok(vec![ASTComponent::Closed {
            closed,
            ignored_properties: ignored_properties(rdf, budget.clone())?.into_iter().collect(),
        }])
    })
}

fn ignored_properties<RDF: FocusRDF>(rdf: &mut RDF, budget: Arc<ParseBudget>) -> Result<Vec<IriS>, RDFError> {
    let Some(list) = one_value(rdf, &ShaclVocab::sh_ignored_properties())? else {
        return Ok(Vec::new());
    };
    rdf.set_focus(&list);
    iris_of::<RDF>(&list_with_budget(budget).parse_focused(rdf)?)
}
