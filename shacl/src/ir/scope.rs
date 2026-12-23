#[cfg(feature = "sparql-constraints")]
use crate::error::NodeExprEvalError;
use crate::ir::IRNodeExpr;
#[cfg(feature = "sparql-constraints")]
use oxrdf::Variable;
use rudof_iri::IriS;
use std::collections::HashMap;

/// The scope that a node expression is evaluated in.
#[derive(Debug, Clone)]
pub enum Scope<'e, T> {
    /// The values of the variables, which `shnex:var` reads.
    Variables(HashMap<String, T>),
    /// The arguments of a custom list parameter function, which `shnex:arg` reads by their index.
    /// An optional one can be unbound.
    Arguments(Vec<Option<T>>),
    /// The arguments of a custom named parameter function, which `shnex:arg` evaluates by the path
    /// of their parameter.
    Expressions(&'e [(IriS, IRNodeExpr)]),
}

impl<T> Default for Scope<'_, T> {
    fn default() -> Self {
        Self::Variables(HashMap::new())
    }
}

#[cfg(feature = "sparql-constraints")]
impl<T> Scope<'_, T> {
    /// The variables that a SPARQL query has pre-bound in this scope, sorted by name.
    pub(crate) fn variables(&self) -> Result<Vec<(String, &T)>, NodeExprEvalError> {
        let mut variables: Vec<(String, &T)> = match self {
            Self::Variables(values) => values.iter().map(|(name, value)| (name.clone(), value)).collect(),
            Self::Arguments(values) => {
                let bound = values.iter().enumerate();
                let bound = bound.filter_map(|(index, value)| Some((index, value.as_ref()?)));
                bound.map(|(index, value)| (format!("arg{index}"), value)).collect()
            },
            Self::Expressions([]) => Vec::new(),
            Self::Expressions([(parameter, _), ..]) => {
                return Err(NodeExprEvalError::SparqlVariableName(format!("arg{parameter}")));
            },
        };
        variables.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (name, _) in &variables {
            if name == "this" {
                return Err(NodeExprEvalError::SparqlThisInScope);
            }
            if Variable::new(name).is_err() {
                return Err(NodeExprEvalError::SparqlVariableName(name.clone()));
            }
        }
        Ok(variables)
    }
}
