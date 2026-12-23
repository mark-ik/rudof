use crate::error::IRError;
use crate::ir::error::NodeExprEvalError;
use crate::ir::{IRSchema, Scope};
use crate::validator::constraints::inject_values_into_where;
use crate::validator::engine::Engine;
use prefixmap::PrefixMap;
use rudof_rdf::rdf_core::NeighsRDF;
use rudof_rdf::rdf_core::term::Object;
use std::fmt::{Debug, Display, Formatter};

/// `sh:select`: the bindings of the only variable a SPARQL SELECT query projects.
#[derive(Debug, Clone)]
pub struct Select {
    query: String,
    prefixes: PrefixMap,
}

impl Select {
    pub fn new(query: String, prefixes: PrefixMap) -> Self {
        Self { query, prefixes }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn prefixes(&self) -> &PrefixMap {
        &self.prefixes
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let header = prefix_header(&self.prefixes);
        let bindings = bindings(focus, scope)?;
        if has_blank_node::<Rdf>(&bindings)? {
            let query = format!("{header}{}", self.query);
            return Ok(runner.select_values_prebound(store, &query, &borrowed(&bindings))?);
        }
        let query = format!(
            "{header}{}",
            inject_values_into_where(&self.query, &values_clause(&bindings))
        );
        Ok(runner.select_values(store, &query)?)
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
}

impl SparqlExpr {
    pub fn new(expr: String, prefixes: PrefixMap) -> Self {
        Self { expr, prefixes }
    }

    pub fn expr(&self) -> &str {
        &self.expr
    }

    pub fn prefixes(&self) -> &PrefixMap {
        &self.prefixes
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        let header = prefix_header(&self.prefixes);
        let bindings = bindings(focus, scope)?;
        if has_blank_node::<Rdf>(&bindings)? {
            let query = format!("{header}SELECT ({} AS ?result) WHERE {{ }}", self.expr);
            return Ok(runner.select_values_prebound(store, &query, &borrowed(&bindings))?);
        }
        let query = format!(
            "{header}SELECT ({} AS ?result) WHERE {{ {} }}",
            self.expr,
            values_clause(&bindings)
        );
        Ok(runner.select_values(store, &query)?)
    }
}

impl Display for SparqlExpr {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "SparqlExpr({})", self.expr)
    }
}

fn prefix_header(prefixes: &PrefixMap) -> String {
    prefixes
        .iter()
        .map(|(prefix, iri)| format!("PREFIX {prefix}: <{iri}>\n"))
        .collect()
}

/// `$this` bound to the focus node, if there is one, and each variable of the scope to its value.
fn bindings<'a, T>(focus: Option<&'a T>, scope: &'a Scope<'_, T>) -> Result<Vec<(String, &'a T)>, NodeExprEvalError> {
    let this = focus.map(|focus| ("this".to_owned(), focus));
    Ok(this.into_iter().chain(scope.variables()?).collect())
}

fn borrowed<'a, T>(bindings: &'a [(String, &'a T)]) -> Vec<(&'a str, &'a T)> {
    bindings.iter().map(|(name, term)| (name.as_str(), *term)).collect()
}

/// SPARQL has no syntax for a given blank node, so a VALUES clause cannot bind one.
fn has_blank_node<Rdf: NeighsRDF>(bindings: &[(String, &Rdf::Term)]) -> Result<bool, IRError> {
    for (_, term) in bindings {
        if matches!(Rdf::term_as_object(term)?, Object::BlankNode(_)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A VALUES clause that binds each variable of `bindings` to its term.
fn values_clause<T: Display>(bindings: &[(String, &T)]) -> String {
    let names = bindings
        .iter()
        .map(|(n, _)| format!("?{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    let terms = bindings
        .iter()
        .map(|(_, t)| t.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    format!("VALUES ({names}) {{ ({terms}) }}")
}
