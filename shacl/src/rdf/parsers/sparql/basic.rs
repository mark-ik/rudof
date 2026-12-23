use crate::ast::ASTComponent;
use crate::rdf::parsers::constraint::{Constraint, add_declarations, one_value_as, overrides_of};
use crate::rdf::parsers::non_shape::message;
use crate::types::Overrides;
use prefixmap::PrefixMap;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::{
    ParseBudget, SingleBoolPropertyParser, SingleStringPropertyParser, ValuesPropertyParser,
};
use rudof_rdf::rdf_core::parser::rdf_node_parser::utils::term_to_string;
use rudof_rdf::rdf_core::parser::rdf_node_parser::{ParserExt, RDFNodeParse};
use rudof_rdf::rdf_core::vocabs::{OwlVocab, ShaclVocab};
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::collections::HashSet;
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
                prefixes: prefixes_at(rdf, &node)?,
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

pub(super) fn prefixes_at<RDF: FocusRDF>(rdf: &mut RDF, node: &RDF::Term) -> Result<Option<PrefixMap>, RDFError> {
    rdf.set_focus(node);
    let mut pm = PrefixMap::new();
    let mut visited = HashSet::new();
    for prefix_node in ValuesPropertyParser::new(ShaclVocab::sh_prefixes()).parse_focused(rdf)? {
        collect_prefixes(rdf, &prefix_node, &mut pm, &mut visited);
    }
    rdf.set_focus(node);
    Ok((!pm.is_empty()).then_some(pm))
}

/// Collects `(prefix, namespace)` pairs from a SHACL prefix ontology node.
///
/// Follows `sh:declare` to pick up `sh:prefix` / `sh:namespace` pairs, and
/// `owl:imports` to include prefixes declared in imported ontologies.
pub(crate) fn collect_prefixes<RDF: FocusRDF>(
    rdf: &mut RDF,
    node: &RDF::Term,
    out: &mut PrefixMap,
    visited: &mut HashSet<String>,
) {
    // A loop, as a long chain of imports would overflow the stack
    let mut pending = vec![node.clone()];
    while let Some(node) = pending.pop() {
        if !visited.insert(node.to_string()) {
            continue;
        }

        rdf.set_focus(&node);

        // sh:declare: bnodes with sh:prefix and sh:namespace
        if let Ok(decl_nodes) = ValuesPropertyParser::new(ShaclVocab::sh_declare()).parse_focused(rdf) {
            for decl in decl_nodes {
                rdf.set_focus(&decl);
                let prefix = SingleStringPropertyParser::new(ShaclVocab::sh_prefix()).parse_focused(rdf);
                let ns = SingleStringPropertyParser::new(ShaclVocab::sh_namespace()).parse_focused(rdf);
                if let (Ok(p), Ok(n)) = (prefix, ns)
                    && let Ok(iri) = IriS::new(&n)
                {
                    out.add_prefix(&p, iri);
                }
            }
            rdf.set_focus(&node);
        }

        // owl:imports
        if let Ok(import_nodes) = ValuesPropertyParser::new(OwlVocab::owl_imports()).parse_focused(rdf) {
            pending.extend(import_nodes);
        }
    }
}

pub(crate) fn basic_sparql<RDF: FocusRDF>(
    budget: Arc<ParseBudget>,
) -> impl RDFNodeParse<RDF, Output = Vec<Constraint>> {
    BasicSparqlConstraintParser(budget, PhantomData)
}
