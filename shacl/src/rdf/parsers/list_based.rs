//! The parameters that apply to value nodes that are SHACL lists, all of them new in SHACL 1.2

use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, constraint_of_one_value};
use crate::rdf::parsers::shape_based::constraint_per_shape;
use crate::rdf::parsers::utils::{term_as, term_is_true, term_to_count};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn member_shape<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_per_shape(ShaclVocab::sh_member_shape(), budget, ASTComponent::MemberShape)
}

pub(crate) fn min_list_length<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    list_length(ShaclVocab::sh_min_list_length(), budget, ASTComponent::MinListLength)
}

pub(crate) fn max_list_length<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    list_length(ShaclVocab::sh_max_list_length(), budget, ASTComponent::MaxListLength)
}

fn list_length<RDF: FocusRDF>(
    parameter: IriS,
    budget: Arc<ParseBudget>,
    component: fn(usize) -> ASTComponent,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(parameter, budget, term_as(term_to_count::<RDF>).map(component))
}

pub(crate) fn unique_members<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    constraint_of_one_value(
        ShaclVocab::sh_unique_members(),
        budget,
        term_as(term_is_true::<RDF>).map(ASTComponent::UniqueMembers),
    )
}
