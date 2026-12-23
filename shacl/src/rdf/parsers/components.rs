use crate::rdf::parsers::basic_sparql;
use crate::rdf::parsers::constraint::{Constraint, constraint};
use crate::rdf::parsers::{
    and, class, closed, datatype, deactivated, disjoint, equals, expression, has_value, in_component, language_in,
    less_than, less_than_or_equals, max_count, max_exclusive, max_inclusive, max_length, max_list_length, member_shape,
    min_count, min_exclusive, min_inclusive, min_length, min_list_length, node, node_by_expression, node_kind, not, or,
    pattern, qualified_value_shape, root_class, single_line, some_value, subset_of, unique_lang, unique_members,
    unique_values_for, xone,
};
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn components<RDF: FocusRDF>(budget: Arc<ParseBudget>) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    let parsers: Vec<Box<dyn RDFNodeParse<RDF, Output = Vec<Constraint>>>> = vec![
        // Value type
        Box::new(node_kind(budget.clone())),
        Box::new(datatype(budget.clone())),
        // Cardinality
        Box::new(constraint([ShaclVocab::sh_min_count()], &budget, min_count())),
        Box::new(constraint([ShaclVocab::sh_max_count()], &budget, max_count())),
        // Value range
        Box::new(constraint([ShaclVocab::sh_min_inclusive()], &budget, min_inclusive())),
        Box::new(constraint([ShaclVocab::sh_min_exclusive()], &budget, min_exclusive())),
        Box::new(constraint([ShaclVocab::sh_max_inclusive()], &budget, max_inclusive())),
        Box::new(constraint([ShaclVocab::sh_max_exclusive()], &budget, max_exclusive())),
        // String based
        Box::new(constraint([ShaclVocab::sh_min_length()], &budget, min_length())),
        Box::new(constraint([ShaclVocab::sh_max_length()], &budget, max_length())),
        Box::new(constraint(
            [ShaclVocab::sh_pattern(), ShaclVocab::sh_flags()],
            &budget,
            pattern(),
        )),
        Box::new(single_line(budget.clone())),
        Box::new(language_in(budget.clone())),
        Box::new(constraint([ShaclVocab::sh_unique_lang()], &budget, unique_lang())),
        // List constraint components - SHACL 1.2
        Box::new(member_shape(budget.clone())),
        Box::new(min_list_length(budget.clone())),
        Box::new(max_list_length(budget.clone())),
        Box::new(unique_members(budget.clone())),
        // Property pair
        Box::new(equals(budget.clone())),
        Box::new(disjoint(budget.clone())),
        Box::new(less_than(budget.clone())),
        Box::new(less_than_or_equals(budget.clone())),
        Box::new(subset_of(budget.clone())),
        // Logical constraint components
        Box::new(not(budget.clone())),
        Box::new(and(budget.clone())),
        Box::new(or(budget.clone())),
        Box::new(xone(budget.clone())),
        // Shape based constraint components
        Box::new(node(budget.clone())),
        Box::new(some_value(budget.clone())),
        // property is handled differently
        Box::new(constraint(
            [
                ShaclVocab::sh_qualified_value_shape(),
                ShaclVocab::sh_qualified_min_count(),
                ShaclVocab::sh_qualified_max_count(),
                ShaclVocab::sh_qualified_value_shapes_disjoint(),
            ],
            &budget,
            qualified_value_shape(),
        )),
        // Node expression based constraint components - SHACL 1.2
        Box::new(expression(budget.clone())),
        Box::new(node_by_expression(budget.clone())),
        // Other
        Box::new(constraint(
            [ShaclVocab::sh_closed(), ShaclVocab::sh_ignored_properties()],
            &budget,
            closed(budget.clone()),
        )),
        Box::new(has_value(budget.clone())),
        Box::new(in_component(budget.clone())),
        Box::new(root_class(budget.clone())),
        Box::new(unique_values_for(budget.clone())),
        // Non-validating constraint components

        // SPARQL based constraints and SPARQL based constraint components
        Box::new(basic_sparql(budget.clone())),
        // TODO: deactivated is not a shape component...move this code elsewhere?
        Box::new(constraint([], &budget, deactivated(budget.clone()))),
    ];

    Box::new(class(budget)).combine_many(parsers)
}
