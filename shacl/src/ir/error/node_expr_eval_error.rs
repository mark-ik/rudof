use crate::ir::node_exprs::{IfExpression, Var};
use rudof_iri::IriS;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum NodeExprEvalError {
    #[error("The shnex:var value ({0}) is invalid, it must be a non-empty string")]
    EmptyVar(Var),

    #[error("The IfExpression ({0}) is invalid, shnex:else or shnex:then required")]
    IfBodyError(IfExpression),

    #[error("There is no focus node, but the expression ({0}) needs one")]
    MissingFNode(String),

    #[error("The focus node expression for ({0}) must evaluate to exactly one node, but got {1}")]
    MultipleFocusNodes(String, usize),

    /// `index` is the place of the argument, from 0.
    #[error("Each argument of {expr} must evaluate to at most one node, but the one at {index} got {found}")]
    MultipleArgumentNodes { expr: String, index: usize, found: usize },

    #[error("The body of a list parameter function must evaluate to at most one node, but for {0} it got {1}")]
    MultipleOutputNodes(String, usize),

    /// What SPARQL calls an error, such as a division by zero.
    #[error("The SPARQL function {0} has no value")]
    SparqlFunction(String),

    #[error("The shapes graph does not define the function {0}")]
    UnknownFunction(IriS),

    #[error("The classes of {0} must be IRIs, but one is {1}")]
    ClassNotIri(String, String),

    #[error("Expected a numeric literal, but got: {0}")]
    NotNumeric(String),

    #[error("Evaluating the node expression for one focus node took more than {0} steps")]
    TooManySteps(usize),

    #[error("Evaluating the node expression evaluated others inside one another, more than {0} levels deep")]
    TooDeep(usize),

    #[error("The targets of {0} depend on the values that it derives for them")]
    CyclicTargets(String),

    #[error("{0} depends on itself through sh:deactivated")]
    CyclicNodesMatching(String),

    #[error("A SPARQL node expression cannot bind a blank node: the data graph cannot pre-bind variables")]
    SparqlPrebindingUnsupported,

    #[error("A SPARQL node expression cannot run on a scope with a variable named this")]
    SparqlThisInScope,

    #[error("A SPARQL node expression cannot run on a scope with {0}, which is not the name of a SPARQL variable")]
    SparqlVariableName(String),

    #[error("SPARQL node expressions need a data graph that answers SPARQL queries")]
    SparqlUnsupported,

    #[error("The SPARQL query of a node expression failed: {0}")]
    SparqlQuery(String),

    #[error("The SPARQL query of a node expression must project exactly one variable, but it projects {0}")]
    SparqlProjection(usize),
}

#[cfg(feature = "sparql-constraints")]
impl NodeExprEvalError {
    /// Whether the specification defines the error as a failure of the expression, which some
    /// functions of SPARQL can ignore. A limit of this processor, or of the data graph, is not one.
    pub(crate) fn is_failure(&self) -> bool {
        match self {
            Self::EmptyVar(_)
            | Self::IfBodyError(_)
            | Self::MissingFNode(_)
            | Self::MultipleFocusNodes(..)
            | Self::MultipleArgumentNodes { .. }
            | Self::MultipleOutputNodes(..)
            | Self::SparqlFunction(_)
            | Self::ClassNotIri(..)
            | Self::NotNumeric(_)
            | Self::SparqlThisInScope
            | Self::SparqlVariableName(_) => true,
            Self::UnknownFunction(_)
            | Self::TooManySteps(_)
            | Self::TooDeep(_)
            | Self::CyclicTargets(_)
            | Self::CyclicNodesMatching(_)
            | Self::SparqlPrebindingUnsupported
            | Self::SparqlUnsupported
            | Self::SparqlQuery(_)
            | Self::SparqlProjection(_) => false,
        }
    }
}
