use crate::ast::ASTSchema;
use crate::ir::error::IRError;
use crate::ir::node_expr_register::Shapes;
use crate::ir::{IRNodeExpr, IRSchema, ShapeLabelIdx};
use crate::types::{Function, Functions};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::BuildRDF;
use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfsVocab, ShaclVocab};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// A function that the shapes graph defines for its node expressions, compiled.
#[derive(Debug, Clone)]
pub struct IRFunction {
    definition: Function<IRNodeExpr>,
    /// The shapes that a call refers to, also through the functions that its body calls.
    shapes: BTreeSet<ShapeLabelIdx>,
}

impl IRFunction {
    pub(crate) fn compile_all(ast: &ASTSchema, ir: &mut IRSchema) -> Result<BTreeMap<IriS, Self>, IRError> {
        let mut definitions = Functions::new();
        for (id, function) in ast.functions() {
            let body = IRNodeExpr::compile(&function.body, ast, ir)?;
            let definition = Function {
                kind: function.kind,
                parameters: function.parameters.clone(),
                body,
            };
            definitions.insert(id.clone(), definition);
        }
        let shapes: Vec<_> = definitions.keys().map(|id| shapes_of(id, &definitions)).collect();
        let functions = definitions.into_iter().zip(shapes);
        Ok(functions
            .map(|((id, definition), shapes)| (id, Self { definition, shapes }))
            .collect())
    }

    pub fn definition(&self) -> &Function<IRNodeExpr> {
        &self.definition
    }

    pub fn body(&self) -> &IRNodeExpr {
        &self.definition.body
    }

    pub(crate) fn shapes(&self) -> &BTreeSet<ShapeLabelIdx> {
        &self.shapes
    }

    /// Writes the declaration of the function `id` to `graph`.
    pub(crate) fn register<RDF: BuildRDF>(&self, id: &IriS, graph: &mut RDF, shapes: &Shapes) -> Result<(), IRError> {
        let Function { kind, parameters, body } = &self.definition;
        let function: RDF::Subject = id.clone().into();
        let [class, superclass] = kind.classes().map(RDF::Term::from);
        let mut triples = vec![
            (function.clone(), RdfVocab::rdf_type(), class),
            (function.clone(), RdfsVocab::rdfs_subclass_of_str(), superclass),
        ];
        for parameter in parameters {
            let term = RDF::object_as_term(&parameter.node);
            let node = RDF::term_as_subject(&term)?;
            triples.push((function.clone(), ShaclVocab::sh_parameter(), term));
            triples.push((node.clone(), ShaclVocab::sh_path(), parameter.path.clone().into()));
            for (property, flag) in [
                (ShaclVocab::sh_key_parameter(), parameter.key),
                (ShaclVocab::sh_optional(), parameter.optional),
            ] {
                if flag {
                    let flag: RDF::Literal = true.into();
                    triples.push((node.clone(), property, flag.into()));
                }
            }
        }
        triples.push((
            function,
            ShaclVocab::sh_body_expression(),
            body.register(graph, shapes)?,
        ));
        for (subject, predicate, object) in triples {
            graph
                .add_triple(subject, predicate, object)
                .map_err(IRError::add_triple::<RDF>)?;
        }
        Ok(())
    }
}

/// The shapes that the body of the function `id` refers to, also through the functions that it calls.
fn shapes_of(id: &IriS, functions: &Functions<IRNodeExpr>) -> BTreeSet<ShapeLabelIdx> {
    let mut shapes = BTreeSet::new();
    let mut called = HashSet::from([id]);
    let mut pending: Vec<&IRNodeExpr> = functions.get(id).map(|function| &function.body).into_iter().collect();
    while let Some(expr) = pending.pop() {
        shapes.extend(expr.referred_shape());
        if let IRNodeExpr::Call(call) = expr
            && called.insert(call.function())
        {
            pending.extend(functions.get(call.function()).map(|function| &function.body));
        }
        pending.extend(expr.nested());
    }
    shapes
}
