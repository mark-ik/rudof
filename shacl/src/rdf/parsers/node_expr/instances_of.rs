use crate::ast::ASTNodeExpr;
use crate::rdf::parsers::node_expr::{Neighs, optional_expr};
use rudof_rdf::rdf_core::vocabs::ShaclNodeExprVocab;
use rudof_rdf::rdf_core::{FocusRDF, RDFError};

pub(crate) fn instances_of<RDF: FocusRDF>(
    neighs: &Neighs<RDF>,
    rdf: &mut RDF,
    _: &RDF::Term,
    depth: usize,
    steps: &mut usize,
) -> Result<Option<ASTNodeExpr>, RDFError> {
    let classes = optional_expr::<RDF>(neighs, &ShaclNodeExprVocab::shnex_instances_of(), rdf, depth, steps)?;
    Ok(classes.map(|classes| ASTNodeExpr::InstancesOf(classes.into())))
}
