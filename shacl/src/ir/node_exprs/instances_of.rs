use crate::error::{IRError, NodeExprEvalError};
use crate::ir::node_expr::IRNodeExpr;
use crate::ir::{IRSchema, Scope};
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::NeighsRDF;
use rudof_rdf::rdf_core::term::Term;
use std::collections::HashSet;
use std::fmt::{Debug, Display, Formatter};

#[derive(Debug, Clone)]
pub struct InstancesOf {
    classes: Box<IRNodeExpr>,
}

impl InstancesOf {
    pub fn new(classes: IRNodeExpr) -> Self {
        Self {
            classes: classes.into(),
        }
    }

    pub fn classes(&self) -> &IRNodeExpr {
        &self.classes
    }
}

impl InstancesOf {
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let classes = self.classes.evaluate(store, focus, scope, runner, ir)?;
        if let Some(node) = classes.iter().find(|class| !class.is_iri()) {
            return Err(NodeExprEvalError::ClassNotIri(self.to_string(), node.to_string()).into());
        }

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for class in &classes {
            let instances = store
                .shacl_instances_of(class)
                .map_err(|e| IRError::from_rdf_err::<Rdf>("compute SHACL instances", e))?;
            out.extend(instances.map(Rdf::Term::from).filter(|node| seen.insert(node.clone())));
        }
        Ok(out)
    }
}

impl Display for InstancesOf {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "InstancesOf({})", self.classes())
    }
}
