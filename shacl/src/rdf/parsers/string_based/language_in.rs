use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_per_value};
use crate::rdf::parsers::utils::list_with_budget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::term::literal::Lang;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn language_in<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_value(
        ShaclVocab::sh_language_in(),
        budget.clone(),
        list_with_budget(budget).flat_map(cnv_language_in_list::<RDF>),
    )
}

fn cnv_language_in_list<RDF: FocusRDF>(terms: Vec<RDF::Term>) -> Result<ASTComponent, RDFError> {
    let langs: Vec<Lang> = terms.iter().flat_map(RDF::term_as_lang).collect();
    Ok(ASTComponent::LanguageIn(langs))
}
