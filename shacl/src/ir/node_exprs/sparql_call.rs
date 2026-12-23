use crate::error::{IRError, NodeExprEvalError};
use crate::ir::node_expr::IRNodeExpr;
#[cfg(feature = "sparql-constraints")]
use crate::ir::node_exprs::call::{single_node, single_nodes};
#[cfg(feature = "sparql-constraints")]
use crate::ir::node_exprs::sparql_function::{apply, truth};
use crate::ir::{IRSchema, Scope};
use crate::types::SparqlFunction;
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::NeighsRDF;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::Object;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use std::fmt::{Debug, Display, Formatter};

/// A call of a function or an operator of SPARQL, such as `sparql:concat`.
#[derive(Debug, Clone)]
pub struct SparqlCall {
    function: SparqlFunction,
    arguments: Vec<IRNodeExpr>,
}

impl SparqlCall {
    pub fn new(function: SparqlFunction, arguments: Vec<IRNodeExpr>) -> Self {
        Self { function, arguments }
    }

    pub fn function(&self) -> SparqlFunction {
        self.function
    }

    pub fn arguments(&self) -> &[IRNodeExpr] {
        &self.arguments
    }

    #[cfg(not(feature = "sparql-constraints"))]
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        _: &Rdf,
        _: Option<&Rdf::Term>,
        _: &Scope<'_, Rdf::Term>,
        _: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        Err(NodeExprEvalError::SparqlUnsupported.into())
    }

    #[cfg(feature = "sparql-constraints")]
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        // The node of an argument, or `None` if it is unbound. The functions that can do without one
        // only evaluate the arguments that they need, so that a recursive function can end.
        let mut argument =
            |index: usize| single_node(self, index, &self.arguments[index], store, focus, scope, runner, ir);
        let boolean = |value| Rdf::object_as_term(&Object::Literal(ConcreteLiteral::BooleanLiteral(value)));

        let mut failure = None;
        let node = match self.function.name() {
            "bound" => Some(boolean(argument(0)?.is_some())),
            "if" => match argument(0)?.map(|node| truth::<Rdf>(&node)).transpose()?.flatten() {
                Some(true) => argument(1)?,
                Some(false) => argument(2)?,
                None => None,
            },
            "coalesce" => {
                let mut first = None;
                for index in 0..self.arguments.len() {
                    first = skip_failure(argument(index), &mut failure)?;
                    if first.is_some() {
                        break;
                    }
                }
                first
            },
            // One operand with the value `decisive` is enough, also beside one without a value
            name @ ("logical-and" | "logical-or") => {
                let decisive = name == "logical-or";
                let mut value = Some(!decisive);
                for index in 0..self.arguments.len() {
                    let node = skip_failure(argument(index), &mut failure)?;
                    match node.map(|node| truth::<Rdf>(&node)).transpose()?.flatten() {
                        Some(operand) if operand == decisive => return Ok(vec![boolean(decisive)]),
                        Some(_) => {},
                        None => value = None,
                    }
                }
                value.map(boolean)
            },
            _ => {
                let Some(nodes) = single_nodes(self, &self.arguments, store, focus, scope, runner, ir)? else {
                    return Ok(Vec::new());
                };
                apply::<Rdf>(self.function, &nodes)?
            },
        };
        match (node, failure) {
            (Some(node), _) => Ok(vec![node]),
            (None, Some(failure)) => Err(failure),
            (None, None) => Err(NodeExprEvalError::SparqlFunction(self.to_string()).into()),
        }
    }
}

/// The node of an argument whose failure does not have to be one of the function that takes it. The
/// first one is left in `failure`.
#[cfg(feature = "sparql-constraints")]
fn skip_failure<T>(node: Result<Option<T>, IRError>, failure: &mut Option<IRError>) -> Result<Option<T>, IRError> {
    match node {
        Err(error) if error.is_failure() => {
            failure.get_or_insert(error);
            Ok(None)
        },
        node => node,
    }
}

impl Display for SparqlCall {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let arguments: Vec<_> = self.arguments.iter().map(ToString::to_string).collect();
        write!(f, "{}({})", self.function, arguments.join(", "))
    }
}
