use crate::error::IRError;
use crate::ir::derived::add_derived_values;
use crate::ir::error::NodeExprEvalError;
use crate::ir::node_expr::IRNodeExpr;
use crate::ir::node_exprs::focus_nodes;
use crate::ir::{IRSchema, Scope};
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::{NeighsRDF, SHACLPath};
use std::fmt::{Debug, Display, Formatter};

#[derive(Debug, Clone)]
pub struct PathValues {
    path: SHACLPath,
    focus_nodes: Option<Box<IRNodeExpr>>,
}

impl PathValues {
    pub fn new(path: SHACLPath) -> Self {
        Self {
            path,
            focus_nodes: None,
        }
    }

    #[must_use]
    pub fn with_focus_node(mut self, fnode: Option<IRNodeExpr>) -> Self {
        self.focus_nodes = fnode.map(Box::new);
        self
    }

    pub fn path(&self) -> &SHACLPath {
        &self.path
    }

    pub fn focus_nodes(&self) -> Option<&IRNodeExpr> {
        self.focus_nodes.as_deref()
    }
}

impl PathValues {
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let nodes = match &self.focus_nodes {
            None => focus_nodes(focus, self)?,
            Some(fnode) => fnode.evaluate(store, focus, scope, runner, ir)?,
        };

        let focus_node = match nodes.len() {
            0 => return Ok(Vec::new()),
            1 => nodes.into_iter().next().unwrap(),
            n => return Err(NodeExprEvalError::MultipleFocusNodes(self.to_string(), n).into()),
        };

        let values = store.objects_for_shacl_path(&focus_node, &self.path)?;
        let mut values = values.into_iter().collect();
        if let SHACLPath::Predicate { pred } = &self.path {
            add_derived_values(pred, &focus_node, &mut values, store, runner, ir)?;
        }
        Ok(values)
    }
}

impl Display for PathValues {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let fnode = if let Some(fnode) = &self.focus_nodes {
            &format!(" for {fnode}")
        } else {
            ""
        };
        write!(f, "PathValues({}{fnode})", self.path())
    }
}
