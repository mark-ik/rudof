use crate::ast::ASTNodeExpr;
use crate::error::IRError;
use crate::ir::{IRSchema, Scope};
#[cfg(feature = "sparql-constraints")]
use crate::rdf::terms::to_oxrdf;
#[cfg(feature = "sparql-constraints")]
use crate::sparql::PreboundQuery;
use crate::sparql::prefix_header;
use crate::types::Functions;
use crate::validator::engine::Engine;
use prefixmap::PrefixMap;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::NeighsRDF;
use std::fmt::{Debug, Display, Formatter};
#[cfg(feature = "sparql-constraints")]
use std::sync::Arc;

/// `sh:select`: the bindings of the only variable a SPARQL SELECT query projects.
#[derive(Debug, Clone)]
pub struct Select {
    query: String,
    prefixes: PrefixMap,
    prepared: Prepared,
}

impl Select {
    pub(crate) fn compile(
        query: String,
        prefixes: PrefixMap,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<Self, IRError> {
        let prepared = Prepared::new(&format!("{}{query}", prefix_header(&prefixes)), functions)?;
        Ok(Self {
            query,
            prefixes,
            prepared,
        })
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn prefixes(&self) -> &PrefixMap {
        &self.prefixes
    }

    /// The functions of the shapes graph that the query calls.
    pub(crate) fn functions(&self) -> Vec<&IriS> {
        self.prepared.functions()
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        self.prepared.evaluate(store, focus, scope, runner, ir)
    }
}

impl Display for Select {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Select({})", self.query)
    }
}

/// `sh:sparqlExpr`: the value of a SPARQL expression.
#[derive(Debug, Clone)]
pub struct SparqlExpr {
    expr: String,
    prefixes: PrefixMap,
    prepared: Prepared,
}

impl SparqlExpr {
    pub(crate) fn compile(
        expr: String,
        prefixes: PrefixMap,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<Self, IRError> {
        // On its own line, since the expression can end with a comment
        let query = format!("{}SELECT ({expr}\n AS ?result) WHERE {{}}", prefix_header(&prefixes));
        let prepared = Prepared::new(&query, functions)?;
        Ok(Self {
            expr,
            prefixes,
            prepared,
        })
    }

    pub fn expr(&self) -> &str {
        &self.expr
    }

    pub fn prefixes(&self) -> &PrefixMap {
        &self.prefixes
    }

    /// The functions of the shapes graph that the expression calls.
    pub(crate) fn functions(&self) -> Vec<&IriS> {
        self.prepared.functions()
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        self.prepared.evaluate(store, focus, scope, runner, ir)
    }
}

impl Display for SparqlExpr {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "SparqlExpr({})", self.expr)
    }
}

/// The query of a node expression, which only a build with SPARQL parses.
#[cfg(feature = "sparql-constraints")]
#[derive(Debug, Clone)]
struct Prepared(Arc<PreboundQuery>);

#[cfg(feature = "sparql-constraints")]
impl Prepared {
    fn new(query: &str, functions: &Functions<ASTNodeExpr>) -> Result<Self, IRError> {
        Ok(Self(Arc::new(PreboundQuery::of_expression(query, functions)?)))
    }

    fn functions(&self) -> Vec<&IriS> {
        self.0.functions().iter().collect()
    }

    /// Runs the query with `$this` pre-bound to the focus node, if there is one, and each variable
    /// of the scope to its value.
    fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let variables = scope.variables()?;
        let variables = variables.iter().map(|(name, value)| (name.as_str(), *value));
        let bindings = focus
            .map(|focus| ("this", focus))
            .into_iter()
            .chain(variables)
            .map(|(name, value)| Ok((name, to_oxrdf::<Rdf>(value)?)))
            .collect::<Result<Vec<_>, IRError>>()?;
        runner.select_values(store, &self.0, &bindings, ir)
    }
}

#[cfg(not(feature = "sparql-constraints"))]
#[derive(Debug, Clone)]
struct Prepared;

#[cfg(not(feature = "sparql-constraints"))]
impl Prepared {
    fn new(_: &str, _: &Functions<ASTNodeExpr>) -> Result<Self, IRError> {
        Ok(Self)
    }

    fn functions(&self) -> Vec<&IriS> {
        Vec::new()
    }

    fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        _: &Rdf,
        _: Option<&Rdf::Term>,
        _: &Scope<'_, Rdf::Term>,
        _: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        Err(crate::error::NodeExprEvalError::SparqlUnsupported.into())
    }
}
