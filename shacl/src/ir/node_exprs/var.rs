use crate::error::IRError;
use crate::ir::error::NodeExprEvalError;
use crate::ir::node_exprs::focus_nodes;
use crate::ir::{IRSchema, Scope};
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::NeighsRDF;
use std::fmt::{Debug, Display, Formatter};

#[derive(Debug, Clone)]
pub struct Var {
    var: String,
}

impl Var {
    pub fn new(var: String) -> Self {
        Self { var }
    }

    pub fn var(&self) -> &String {
        &self.var
    }
}

impl Var {
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        _: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        _: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        if self.var.is_empty() {
            return Err(NodeExprEvalError::EmptyVar(self.clone()).into());
        }
        if self.var == "focusNode" {
            return Ok(focus_nodes(focus, self)?);
        }

        let Scope::Variables(variables) = scope else {
            return Ok(Vec::new());
        };
        Ok(variables.get(&self.var).cloned().into_iter().collect())
    }
}

impl Display for Var {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Var({})", self.var())
    }
}
