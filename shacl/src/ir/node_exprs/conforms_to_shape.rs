use crate::ast::error::ASTError;
use crate::error::IRError;
use crate::ir::node_expr::IRNodeExpr;
use crate::ir::node_exprs::call::single_nodes;
use crate::ir::{IRSchema, Scope};
use crate::validator::engine::{Engine, Validate};
use crate::validator::nodes::FocusNodes;
use rudof_rdf::rdf_core::NeighsRDF;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use std::fmt::{Debug, Display, Formatter};

#[derive(Debug, Clone)]
pub struct ConformsToShape {
    node: Box<IRNodeExpr>,
    shape: Box<IRNodeExpr>,
}

impl ConformsToShape {
    pub fn new(node: IRNodeExpr, shape: IRNodeExpr) -> Self {
        Self {
            node: node.into(),
            shape: shape.into(),
        }
    }

    pub fn node(&self) -> &IRNodeExpr {
        &self.node
    }

    pub fn shape(&self) -> &IRNodeExpr {
        &self.shape
    }
}

impl ConformsToShape {
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let arguments = single_nodes(self, [self.node(), self.shape()], store, focus, scope, runner, ir)?;
        let Some([node, shape]) = arguments.as_deref() else {
            return Ok(Vec::new());
        };

        let shape = Rdf::term_as_object(shape)?;
        let idx = *ir.get_idx(&shape).ok_or_else(|| IRError::from(ASTError::from(shape)))?;
        let shape = ir.get_shape_from_idx_e(&idx)?;

        let target = FocusNodes::single(node.clone());
        let outcome = shape.validate(store, runner, Some(&target), None, ir)?;

        Ok(vec![Rdf::object_as_term(&Object::Literal(
            ConcreteLiteral::BooleanLiteral(runner.conforms(&outcome)),
        ))])
    }
}

impl Display for ConformsToShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "ConformsToShape({}, {})", self.node(), self.shape())
    }
}
