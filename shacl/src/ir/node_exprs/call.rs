use crate::error::{IRError, NodeExprEvalError};
use crate::ir::node_expr::IRNodeExpr;
use crate::ir::{IRSchema, Scope};
use crate::types::Arguments;
use crate::validator::engine::Engine;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::NeighsRDF;
use std::fmt::{Debug, Display, Formatter};

/// A call of a function that the shapes graph defines.
#[derive(Debug, Clone)]
pub struct Call {
    function: IriS,
    arguments: Arguments<IRNodeExpr>,
}

impl Call {
    pub fn new(function: IriS, arguments: Arguments<IRNodeExpr>) -> Self {
        Self { function, arguments }
    }

    pub fn function(&self) -> &IriS {
        &self.function
    }

    pub fn arguments(&self) -> &Arguments<IRNodeExpr> {
        &self.arguments
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let function = ir
            .function(&self.function)
            .ok_or_else(|| NodeExprEvalError::UnknownFunction(self.function.clone()))?;
        match &self.arguments {
            Arguments::Named(arguments) => {
                let scope = Scope::Expressions(arguments);
                function.body().evaluate(store, focus, &scope, runner, ir)
            },
            Arguments::List(arguments) => {
                let Some(arguments) = single_nodes(self, arguments, store, focus, scope, runner, ir)? else {
                    return Ok(Vec::new());
                };
                let scope = Scope::Arguments(arguments.into_iter().map(Some).collect());
                let nodes = function.body().evaluate(store, focus, &scope, runner, ir)?;
                if nodes.len() > 1 {
                    return Err(NodeExprEvalError::MultipleOutputNodes(self.to_string(), nodes.len()).into());
                }
                Ok(nodes)
            },
        }
    }
}

impl Display for Call {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.function, self.arguments)
    }
}

/// The output node of each of the `arguments` of the list parameter function that `expr` calls, or
/// `None` if one of them has no output node.
pub(crate) fn single_nodes<'e, Rdf: NeighsRDF + Debug>(
    expr: &impl Display,
    arguments: impl IntoIterator<Item = &'e IRNodeExpr>,
    store: &Rdf,
    focus: Option<&Rdf::Term>,
    scope: &Scope<'_, Rdf::Term>,
    runner: &mut dyn Engine<Rdf>,
    ir: &IRSchema,
) -> Result<Option<Vec<Rdf::Term>>, IRError> {
    let mut nodes = Some(Vec::new());
    // All of them are evaluated, since a failure goes before an argument without an output node
    for (index, argument) in arguments.into_iter().enumerate() {
        let node = single_node(expr, index, argument, store, focus, scope, runner, ir)?;
        nodes = nodes.zip(node).map(|(mut nodes, node)| {
            nodes.push(node);
            nodes
        });
    }
    Ok(nodes)
}

/// The output node of the argument at `index` of `expr`, if it has one. More than one is a failure.
pub(crate) fn single_node<Rdf: NeighsRDF + Debug>(
    expr: &impl Display,
    index: usize,
    argument: &IRNodeExpr,
    store: &Rdf,
    focus: Option<&Rdf::Term>,
    scope: &Scope<'_, Rdf::Term>,
    runner: &mut dyn Engine<Rdf>,
    ir: &IRSchema,
) -> Result<Option<Rdf::Term>, IRError> {
    let mut nodes = argument.evaluate(store, focus, scope, runner, ir)?;
    match nodes.len() {
        0 | 1 => Ok(nodes.pop()),
        found => Err(NodeExprEvalError::MultipleArgumentNodes {
            expr: expr.to_string(),
            index,
            found,
        }
        .into()),
    }
}
