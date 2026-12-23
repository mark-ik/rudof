use crate::ast::ASTPropertyShape;
use crate::rdf::parsers::components::components;
use crate::rdf::parsers::node_expr::single_node_expr;
use crate::rdf::parsers::non_shape::{description, message, name, order};
use crate::rdf::parsers::{conditions, path, property, reifier_shape, severity, targets};
use rudof_rdf::rdf_core::FocusRDF;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{
    FocusParser, HasTypeParser, ObjectParser, ParseBudget, SetFocusParser, SuccessParser,
};
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::sync::Arc;

pub(crate) fn property_shape<RDF: FocusRDF + 'static>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = ASTPropertyShape> {
    FocusParser::new().then(move |focus: RDF::Term| {
        let budget = budget.clone();
        HasTypeParser::new(ShaclVocab::sh_property_shape())
            .optional()
            .with(
                ObjectParser::new()
                    .and(path(budget.clone()))
                    .then(move |(id, path)| SuccessParser::new(ASTPropertyShape::new(id, path))),
            )
            .then(move |ps| SetFocusParser::new(focus.clone()).with(SuccessParser::new(ps)))
            .then(|ps| severity().flat_map(move |sev| Ok(ps.clone().with_severity(sev))))
            .then(|ps| message().flat_map(move |msg| Ok(ps.clone().with_message(msg))))
            .then(|ps| name().optional().flat_map(move |name| Ok(ps.clone().with_name(name))))
            .then(|ps| {
                order()
                    .optional()
                    .flat_map(move |order| Ok(ps.clone().with_order(order)))
            })
            .then(|ps| {
                description()
                    .optional()
                    .flat_map(move |desc| Ok(ps.clone().with_description(desc)))
            })
            .then(|ps| conditions().flat_map(move |cs| Ok(ps.clone().with_conditions(cs))))
            .then({
                let budget = budget.clone();
                move |ps| targets(budget.clone()).flat_map(move |ts| Ok(ps.clone().with_targets(ts)))
            })
            .then({
                let budget = budget.clone();
                move |ps| {
                    single_node_expr(ShaclVocab::sh_values(), budget.clone())
                        .flat_map(move |values| Ok(ps.clone().with_values(values)))
                }
            })
            .then({
                let budget = budget.clone();
                move |ps| {
                    single_node_expr(ShaclVocab::sh_default_value(), budget.clone())
                        .flat_map(move |default| Ok(ps.clone().with_default_value(default)))
                }
            })
            .then(move |ps| {
                let budget = budget.clone();
                property(budget.clone())
                    .and(components(budget.clone()))
                    .and(reifier_shape(budget))
                    .flat_map(move |((prop_shapes, cs), reifier_shapes)| {
                        let mut ps = ps.clone();
                        ps.extend_property_shapes(prop_shapes);
                        ps.extend_constraints(cs);
                        ps.extend_constraints(reifier_shapes);
                        Ok(ps)
                    })
            })
    })
}
