use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::utils::list_with_budget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_string;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::term::literal::Lang;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::sync::Arc;

pub(crate) fn language_in<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_language_in(),
        budget.clone(),
        list_with_budget(budget).flat_map(|terms| {
            let ranges = terms.iter().map(language_range::<RDF>);
            ranges.collect::<Result<_, _>>().map(ASTComponent::LanguageIn)
        }),
    )
}

/// Reads a basic language range of RFC 4647: a language tag or `*`.
fn language_range<RDF: FocusRDF>(term: &RDF::Term) -> Result<String, RDFError> {
    let range = term_to_string::<RDF>(term)?;
    if range != "*" {
        Lang::new(range.as_str()).map_err(|_| RDFError::TermAsLang { term: term.to_string() })?;
    }
    Ok(range)
}
