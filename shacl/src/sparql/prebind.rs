//! Queries that run with pre-bound variables: Appendix A of SHACL 1.0 and of SHACL-SPARQL 1.2, whose
//! restrictions on the queries differ.

use super::algebra::{Part, property_path};
use super::calls::UNBOUND;
use crate::ast::ASTNodeExpr;
use crate::error::{IRError, NodeExprEvalError, ValidationError};
use crate::types::{FunctionKind, Functions};
use crate::validator::ShaclEdition;
use oxrdf::{BlankNode, Literal, NamedNode, Term, Variable};
use oxsdatatypes::DateTime;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::SHACLPath;
use rudof_rdf::rdf_core::query::QueryFunction;
use rudof_rdf::rdf_core::vocabs::{RdfVocabulary, SparqlVocab, XsdVocab};
use spargebra::algebra::{Expression, Function, GraphPattern, PropertyPathExpression};
use spargebra::term::{GroundTerm, NamedNodePattern, TermPattern, TriplePattern};
use spargebra::{Query, SparqlParser};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::mem::take;
use std::sync::Arc;

/// The variable that stands for the path of a property shape.
const PATH: &str = "PATH";

/// The start of the names of the functions that return a term that SPARQL cannot write.
const TERM: &str = "urn:rudof:shacl:term:";

/// A SELECT or ASK query of a shapes graph, which runs with some of its variables pre-bound.
#[derive(Debug, Clone)]
pub struct PreboundQuery {
    pub(super) query: Query,
    uses: Uses,
    /// What only SHACL 1.0 excludes.
    excluded_by_1_0: Option<&'static str>,
    /// The functions of the shapes graph that the query calls.
    functions: BTreeSet<IriS>,
}

pub(super) fn invalid(detail: &str) -> ValidationError {
    ValidationError::QueryError(format!("Invalid SHACL-SPARQL query: {detail}"))
}

impl PreboundQuery {
    /// Parses the query of a constraint, or of a validator of a constraint component with the
    /// parameters `parameters`. The path of a property shape replaces `$PATH`, which is a variable
    /// like any other for a node shape.
    pub(crate) fn of_constraint(
        text: &str,
        ask: bool,
        parameters: &[&str],
        path: Option<&SHACLPath>,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<Self, ValidationError> {
        let mut query = Self::parse(text, path, functions)?;
        let mut required = vec!["this"];
        match (ask, query.is_ask()) {
            (true, true) => required.push("value"),
            (false, false) => {},
            (true, false) => return Err(invalid("expected an ASK query")),
            (false, true) => return Err(invalid("expected a SELECT query")),
        }
        required.extend(parameters);
        query.check(required.iter().copied())?;
        if query.uses.path_elsewhere {
            return Err(invalid("$PATH can only be the predicate of a triple pattern"));
        }

        let projects = |variables: &[Variable], name: &str| variables.iter().any(|v| v.as_str() == name);
        let [own, subqueries @ ..] = query.uses.projections.as_slice() else {
            return Err(invalid("it has no projection"));
        };
        if !ask && !projects(own, "this") {
            return Err(invalid("SELECT must project the variable this"));
        }
        query.excluded_by_1_0 = if query.uses.values {
            Some("SHACL 1.0 excludes VALUES")
        } else if subqueries
            .iter()
            .any(|v| !required.iter().all(|name| projects(v, name)))
        {
            Some("SHACL 1.0 excludes a subquery that omits a potentially pre-bound variable")
        } else if query.check(["shapesGraph", "currentShape"]).is_err() {
            Some("AS binds shapesGraph or currentShape, which SHACL 1.0 can pre-bind")
        } else {
            None
        };
        Ok(query)
    }

    /// Parses the query of a node expression, which projects exactly one variable.
    pub(crate) fn of_expression(text: &str, functions: &Functions<ASTNodeExpr>) -> Result<Self, IRError> {
        let query = Self::parse(text, None, functions)?;
        if query.is_ask() {
            return Err(invalid("expected a SELECT query").into());
        }
        match query.uses.projections.first().map_or(0, Vec::len) {
            1 => Ok(query),
            projected => Err(NodeExprEvalError::SparqlProjection(projected).into()),
        }
    }

    fn parse(
        text: &str,
        path: Option<&SHACLPath>,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<Self, ValidationError> {
        let parsed = SparqlParser::new().parse_query(text);
        let mut query = parsed.map_err(|e| invalid(&e.to_string()))?;
        let (Query::Select { pattern, .. } | Query::Ask { pattern, .. }) = &mut query else {
            return Err(invalid("expected a SELECT or ASK query"));
        };
        let mut uses = Uses::default();
        uses.read(Part::Pattern(pattern))?;
        let mut rewrite = Rewrite {
            path: path.map(property_path).transpose()?,
            functions,
            variables: &uses.variables,
            labels: HashMap::new(),
            next: 0,
            called: BTreeSet::new(),
        };
        rewrite.part(Part::Pattern(pattern), false)?;
        let functions = rewrite.called;
        Ok(Self {
            query,
            uses,
            excluded_by_1_0: None,
            functions,
        })
    }

    pub(crate) fn is_ask(&self) -> bool {
        matches!(self.query, Query::Ask { .. })
    }

    /// Whether the query mentions the variable `name`.
    pub(crate) fn mentions(&self, name: &str) -> bool {
        self.uses.variables.contains(&Variable::new_unchecked(name))
    }

    /// The functions of the shapes graph that the query calls.
    pub(crate) fn functions(&self) -> &BTreeSet<IriS> {
        &self.functions
    }

    /// Fails if `edition` excludes something that the other edition does not.
    pub(crate) fn check_edition(&self, edition: ShaclEdition) -> Result<(), ValidationError> {
        match self.excluded_by_1_0 {
            Some(detail) if edition == ShaclEdition::V1_0 => Err(invalid(detail)),
            _ => Ok(()),
        }
    }

    /// Fails if the query has something that excludes pre-binding the variables `names`.
    fn check<'n>(&self, names: impl IntoIterator<Item = &'n str>) -> Result<(), ValidationError> {
        if let Some(clause) = self.uses.excluded {
            return Err(invalid(&format!("{clause} is excluded by SHACL")));
        }
        for name in names {
            if self.uses.assigned.contains(&Variable::new_unchecked(name)) {
                return Err(invalid(&format!("VALUES or AS binds ${name}, which is pre-bound")));
            }
        }
        Ok(())
    }

    /// The query with each variable of `bindings` pre-bound to its term, and the functions that
    /// return those terms that SPARQL cannot write.
    pub(super) fn bind(
        &self,
        bindings: &[(&str, Term)],
    ) -> Result<(Query, Vec<(NamedNode, QueryFunction)>), ValidationError> {
        // Without a variable to pre-bind, nothing is excluded
        if !bindings.is_empty() {
            self.check(bindings.iter().map(|(name, _)| *name))?;
        }
        let mut functions: Vec<(NamedNode, QueryFunction)> = Vec::new();
        let mut unwritten = Vec::new();
        let (mut variables, mut row) = (Vec::new(), Vec::new());
        for (name, term) in bindings.iter().filter(|(name, _)| self.mentions(name)) {
            let variable = Variable::new_unchecked(*name);
            if let Ok(term) = GroundTerm::try_from(term.clone()) {
                variables.push(variable);
                row.push(Some(term));
            } else {
                unwritten.push((variable, term.clone()));
            }
        }
        let table = (!variables.is_empty() || !unwritten.is_empty()).then(|| {
            let mut table = GraphPattern::Values {
                variables,
                bindings: vec![row],
            };
            for (variable, term) in unwritten {
                let name = NamedNode::new_unchecked(format!("{TERM}{}", functions.len()));
                functions.push((name.clone(), Arc::new(move |_| Some(term.clone()))));
                table = GraphPattern::Extend {
                    inner: Box::new(table),
                    variable,
                    expression: Expression::FunctionCall(Function::Custom(name), Vec::new()),
                };
            }
            table
        });
        let insert = Insert {
            table: table.as_ref(),
            // A query that calls functions can run several times, all of them at the same time
            now: (!self.functions.is_empty()).then(|| DateTime::now().into()),
        };
        let mut query = self.query.clone();
        if let Query::Select { pattern, .. } | Query::Ask { pattern, .. } = &mut query {
            insert.part(Part::Pattern(pattern), true);
        }
        Ok((query, functions))
    }
}

/// What a query uses, as far as it matters for pre-binding.
#[derive(Debug, Clone, Default)]
struct Uses {
    variables: HashSet<Variable>,
    /// The variables that `VALUES` or `AS` binds.
    assigned: HashSet<Variable>,
    /// A clause that no query with a pre-bound variable can have.
    excluded: Option<&'static str>,
    values: bool,
    /// Whether `$PATH` is something else than a predicate.
    path_elsewhere: bool,
    /// The variables that the query projects, and then the ones that each subquery projects.
    projections: Vec<Vec<Variable>>,
}

impl Uses {
    fn read(&mut self, mut part: Part<'_>) -> Result<(), ValidationError> {
        match &mut part {
            Part::Pattern(pattern) => self.read_pattern(pattern)?,
            Part::Expression(Expression::Variable(variable) | Expression::Bound(variable)) => self.mention(variable),
            Part::Expression(_) => {},
        }
        part.parts().into_iter().try_for_each(|part| self.read(part))
    }

    fn read_pattern(&mut self, pattern: &GraphPattern) -> Result<(), ValidationError> {
        match pattern {
            GraphPattern::Bgp { patterns } => patterns.iter().for_each(|triple| self.read_triple(triple)),
            GraphPattern::Path { subject, object, .. } => {
                self.read_term(subject);
                self.read_term(object);
            },
            GraphPattern::Values { variables, .. } => {
                self.values = true;
                variables.iter().for_each(|variable| self.assign(variable));
            },
            GraphPattern::Extend { variable, .. } => self.assign(variable),
            GraphPattern::Group {
                variables, aggregates, ..
            } => {
                let aggregates = aggregates.iter().map(|(variable, _)| variable);
                variables
                    .iter()
                    .chain(aggregates)
                    .for_each(|variable| self.mention(variable));
            },
            GraphPattern::Graph { name, .. } => {
                if let NamedNodePattern::Variable(name) = name {
                    self.mention(name);
                }
            },
            GraphPattern::Project { variables, .. } => {
                // `SELECT *` projects `$PATH` too
                self.variables.extend(variables.iter().cloned());
                self.projections.push(variables.clone());
            },
            GraphPattern::Minus { .. } => self.excluded = Some("MINUS"),
            GraphPattern::Service { .. } => self.excluded = Some("SERVICE"),
            // Only the parser of Oxigraph knows it
            GraphPattern::Lateral { .. } => return Err(invalid("LATERAL is not a part of SPARQL")),
            GraphPattern::Join { .. }
            | GraphPattern::LeftJoin { .. }
            | GraphPattern::Filter { .. }
            | GraphPattern::Union { .. }
            | GraphPattern::OrderBy { .. }
            | GraphPattern::Distinct { .. }
            | GraphPattern::Reduced { .. }
            | GraphPattern::Slice { .. } => {},
        }
        Ok(())
    }

    fn read_triple(&mut self, triple: &TriplePattern) {
        self.read_term(&triple.subject);
        self.read_term(&triple.object);
        if let NamedNodePattern::Variable(variable) = &triple.predicate {
            self.variables.insert(variable.clone());
        }
    }

    fn read_term(&mut self, term: &TermPattern) {
        match term {
            TermPattern::Variable(variable) => self.mention(variable),
            TermPattern::Triple(triple) => self.read_triple(triple),
            _ => {},
        }
    }

    fn assign(&mut self, variable: &Variable) {
        self.mention(variable);
        self.assigned.insert(variable.clone());
    }

    fn mention(&mut self, variable: &Variable) {
        self.path_elsewhere |= variable.as_str() == PATH;
        self.variables.insert(variable.clone());
    }
}

/// Rewrites a query for all its runs.
struct Rewrite<'a> {
    /// The path that replaces `$PATH`.
    path: Option<PropertyPathExpression>,
    functions: &'a Functions<ASTNodeExpr>,
    variables: &'a HashSet<Variable>,
    labels: HashMap<BlankNode, Variable>,
    next: usize,
    called: BTreeSet<IriS>,
}

impl Rewrite<'_> {
    fn part(&mut self, mut part: Part<'_>, mut in_graph: bool) -> Result<(), ValidationError> {
        match &mut part {
            Part::Pattern(pattern) => match &mut **pattern {
                GraphPattern::Bgp { patterns } => {
                    patterns.iter_mut().try_for_each(|triple| self.triple(triple))?;
                    self.divide(pattern);
                },
                GraphPattern::Path { subject, object, .. } => {
                    self.term(subject)?;
                    self.term(object)?;
                },
                GraphPattern::Graph { .. } => in_graph = true,
                // The endpoint does not know the functions of the shapes graph
                GraphPattern::Service { .. } => return Ok(()),
                _ => {},
            },
            Part::Expression(Expression::FunctionCall(Function::Custom(name), arguments)) => {
                self.link(name, arguments, in_graph)?;
            },
            Part::Expression(_) => {},
        }
        part.parts().into_iter().try_for_each(|part| self.part(part, in_graph))
    }

    /// Replaces `$PATH` if the path is a predicate, and names the blank nodes.
    fn triple(&mut self, triple: &mut TriplePattern) -> Result<(), ValidationError> {
        if let (Some(PropertyPathExpression::NamedNode(path)), true) = (&self.path, is_path(triple)) {
            triple.predicate = path.clone().into();
        }
        self.term(&mut triple.subject)?;
        self.term(&mut triple.object)
    }

    /// Names a blank node with a variable that nothing else uses. Pre-binding can divide the triple
    /// patterns that share a blank node, which SPARQL has no text for.
    fn term(&mut self, term: &mut TermPattern) -> Result<(), ValidationError> {
        match term {
            TermPattern::BlankNode(label) => {
                let variable = self.labels.entry(label.clone()).or_insert_with(|| {
                    loop {
                        let variable = Variable::new_unchecked(format!("__rudof_shacl_match_{}", self.next));
                        self.next += 1;
                        if !self.variables.contains(&variable) {
                            break variable;
                        }
                    }
                });
                *term = TermPattern::Variable(variable.clone());
            },
            TermPattern::Triple(triple) => {
                self.triple(triple)?;
                if self.path.is_some() && is_path(triple) {
                    return Err(invalid(
                        "a triple term has no place for a $PATH that is not a predicate",
                    ));
                }
            },
            _ => {},
        }
        Ok(())
    }

    /// Makes a path pattern of each triple pattern that still has `$PATH` as its predicate.
    fn divide(&self, pattern: &mut GraphPattern) {
        let (Some(path), GraphPattern::Bgp { patterns }) = (&self.path, &mut *pattern) else {
            return;
        };
        let (paths, triples): (Vec<_>, Vec<_>) = take(patterns).into_iter().partition(is_path);
        *patterns = triples;
        for triple in paths {
            *pattern = GraphPattern::Join {
                left: Box::new(take(pattern)),
                right: Box::new(GraphPattern::Path {
                    subject: triple.subject,
                    path: path.clone(),
                    object: triple.object,
                }),
            };
        }
    }

    /// Prepares a call of the function `name`, if the shapes graph defines it and SPARQL does not.
    fn link(&mut self, name: &NamedNode, arguments: &mut [Expression], in_graph: bool) -> Result<(), ValidationError> {
        let id = IriS::from(name.clone());
        let Some(function) = self.functions.get(&id) else {
            return Ok(());
        };
        let mut built_in = [XsdVocab::BASE, SparqlVocab::BASE].iter();
        if built_in.any(|namespace| id.as_str().starts_with(namespace)) || function.kind != FunctionKind::List {
            return Ok(());
        }
        if in_graph {
            return Err(invalid(&format!(
                "a GRAPH clause cannot call {name}, because a function only reads the default graph"
            )));
        }
        for parameter in function.parameters.iter().filter(|parameter| parameter.optional) {
            // An error in any argument is an error of the call, unless the argument is optional
            if let Some(argument) = parameter.index().and_then(|index| arguments.get_mut(index)) {
                let unbound = Expression::NamedNode(NamedNode::new_unchecked(UNBOUND));
                let value = std::mem::replace(argument, unbound.clone());
                *argument = Expression::Coalesce(vec![value, unbound]);
            }
        }
        self.called.insert(id);
        Ok(())
    }
}

fn is_path(triple: &TriplePattern) -> bool {
    matches!(&triple.predicate, NamedNodePattern::Variable(variable) if variable.as_str() == PATH)
}

/// Rewrites a query for one run.
struct Insert<'a> {
    table: Option<&'a GraphPattern>,
    /// The value of `NOW()`, or `None` to leave it to the store.
    now: Option<Literal>,
}

impl Insert<'_> {
    /// Joins the table with each part that binds variables on its own, which the specification calls
    /// values insertion. A group starts with an empty basic graph pattern. The parser leaves it out
    /// before `VALUES` and a subquery, so these are joined with the table too.
    ///
    /// `in_projection` is whether `part` is a part of the projection around it, and so not the start
    /// of a subquery.
    fn part(&self, mut part: Part<'_>, in_projection: bool) {
        let mut binds = false;
        let mut modifies = false;
        match &mut part {
            Part::Pattern(pattern) => {
                use GraphPattern::{Bgp, Distinct, Graph, Path, Project, Reduced, Slice, Values};
                modifies = matches!(pattern, Distinct { .. } | Reduced { .. } | Slice { .. });
                binds = match pattern {
                    Bgp { .. } | Path { .. } | Values { .. } => true,
                    Graph { name, .. } => matches!(name, NamedNodePattern::Variable(_)),
                    Project { .. } | Distinct { .. } | Reduced { .. } | Slice { .. } => !in_projection,
                    _ => false,
                };
            },
            Part::Expression(expression) => {
                if let (Some(now), Expression::FunctionCall(Function::Now, _)) = (&self.now, &**expression) {
                    **expression = Expression::Literal(now.clone());
                }
            },
        }
        for part in part.parts() {
            self.part(part, modifies);
        }
        if let (true, Some(table), Part::Pattern(pattern)) = (binds, self.table, part) {
            *pattern = GraphPattern::Join {
                left: Box::new(take(pattern)),
                right: Box::new(table.clone()),
            };
        }
    }
}
