//! Pre-binding of variables in parsed SPARQL, including nested graph patterns: Appendix A of
//! SHACL 1.0 and of SHACL-SPARQL 1.2, whose restrictions on the queries differ.
use crate::error::ValidationError;
use crate::validator::ShaclEdition;
use oxrdf::{BlankNode, NamedNode, Term, Variable};
use rudof_rdf::rdf_core::SHACLPath;
use spargebra::algebra::{
    AggregateExpression, Expression, Function, GraphPattern, OrderExpression, PropertyPathExpression,
};
use spargebra::term::{GroundTerm, NamedNodePattern, TermPattern};
use spargebra::{Query, SparqlParser};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

pub(crate) struct PreboundQuery {
    template: Query,
    variables: HashSet<Variable>,
    pub(crate) shapes_graph: bool,
    pub(crate) current_shape: bool,
}

fn invalid(detail: &str) -> ValidationError {
    ValidationError::QueryError(format!("Invalid SHACL-SPARQL query: {detail}"))
}

impl PreboundQuery {
    pub(crate) fn parse(
        text: &str,
        parameters: &[&str],
        path: Option<&SHACLPath>,
        property_declaration: bool,
        edition: ShaclEdition,
    ) -> Result<Self, ValidationError> {
        let mut template = SparqlParser::new()
            .parse_query(text)
            .map_err(|e| invalid(&e.to_string()))?;
        let (pattern, ask) = match &mut template {
            Query::Select { pattern, .. } => (pattern, false),
            Query::Ask { pattern, .. } => (pattern, true),
            _ => return Err(invalid("expected a SELECT or ASK validator")),
        };
        let mut required = vec!["this"];
        if ask {
            required.push("value");
        }
        required.extend_from_slice(parameters);
        let path = path.map(property_path).transpose()?;
        let variables = RefCell::new(HashSet::new());
        let rewrite = Rewrite {
            required: &required,
            select_query: !ask,
            property_declaration,
            edition,
            path: path.as_ref(),
            collect_variables: Some(&variables),
            ..Default::default()
        };
        rewrite.walk(pattern, true)?;
        Ok(Self {
            template,
            shapes_graph: rewrite.shapes_graph.get(),
            current_shape: rewrite.current_shape.get(),
            variables: variables.into_inner(),
        })
    }

    pub(crate) fn is_ask(&self) -> bool {
        matches!(self.template, Query::Ask { .. })
    }

    pub(crate) fn bind_algebra(
        &self,
        bindings: &[(&str, Term)],
        term_function: Option<&NamedNode>,
    ) -> Result<Query, ValidationError> {
        let mut variables = Vec::new();
        let mut row = Vec::new();
        let mut functions = Vec::new();
        let mut blank_patterns = BlankPatterns::new(self.variables.clone());
        for (name, value) in bindings {
            let variable = Variable::new(*name).map_err(|e| invalid(&e.to_string()))?;
            blank_patterns.variables.insert(variable.clone());
            if let Ok(term) = GroundTerm::try_from(value.clone()) {
                variables.push(variable);
                row.push(Some(term));
            } else {
                let name = term_function
                    .cloned()
                    .ok_or_else(|| invalid("the query store cannot pre-bind this RDF term"))?;
                functions.push((variable, name, oxrdf::Literal::new_simple_literal(value.to_string())));
            }
        }
        let mut table = GraphPattern::Values {
            variables,
            bindings: vec![row],
        };
        for (variable, function, argument) in functions {
            table = GraphPattern::Extend {
                inner: Box::new(table),
                variable,
                expression: Expression::FunctionCall(Function::Custom(function), vec![Expression::Literal(argument)]),
            };
        }
        let mut bound = self.template.clone();
        let pattern = match &mut bound {
            Query::Select { pattern, .. } | Query::Ask { pattern, .. } => pattern,
            _ => unreachable!(),
        };
        Rewrite {
            table: Some(&table),
            blank_patterns: Some(&RefCell::new(blank_patterns)),
            ..Default::default()
        }
        .walk(pattern, true)?;
        Ok(bound)
    }
}

struct BlankPatterns {
    variables: HashSet<Variable>,
    labels: HashMap<BlankNode, Variable>,
    next: usize,
}

impl BlankPatterns {
    fn new(variables: HashSet<Variable>) -> Self {
        Self {
            variables,
            labels: HashMap::new(),
            next: 0,
        }
    }

    /// Query blank labels are anonymous matchers. Values insertion can divide
    /// their original triple block, so carry their shared identity with fresh
    /// variables. The parsed projection is left intact and keeps them hidden.
    fn lower(&mut self, term: &mut TermPattern) {
        let TermPattern::BlankNode(label) = term else {
            return;
        };
        let variable = self.labels.entry(label.clone()).or_insert_with(|| {
            loop {
                let variable = Variable::new_unchecked(format!("__rudof_shacl_match_{}", self.next));
                self.next += 1;
                if self.variables.insert(variable.clone()) {
                    break variable;
                }
            }
        });
        *term = TermPattern::Variable(variable.clone());
    }
}

#[derive(Default)]
struct Rewrite<'a> {
    required: &'a [&'a str],
    select_query: bool,
    property_declaration: bool,
    edition: ShaclEdition,
    table: Option<&'a GraphPattern>,
    path: Option<&'a PropertyPathExpression>,
    collect_variables: Option<&'a RefCell<HashSet<Variable>>>,
    blank_patterns: Option<&'a RefCell<BlankPatterns>>,
    shapes_graph: Cell<bool>,
    current_shape: Cell<bool>,
}

impl Rewrite<'_> {
    fn note(&self, variable: &Variable) {
        if let Some(names) = self.collect_variables {
            names.borrow_mut().insert(variable.clone());
        }
        match variable.as_str() {
            "shapesGraph" => self.shapes_graph.set(true),
            "currentShape" => self.current_shape.set(true),
            _ => {},
        }
    }

    fn potentially_prebound(&self, variable: &Variable) -> bool {
        self.required.contains(&variable.as_str()) || ["shapesGraph", "currentShape"].contains(&variable.as_str())
    }

    fn walk(&self, pattern: &mut GraphPattern, outer: bool) -> Result<(), ValidationError> {
        use GraphPattern::*;
        let visit = |p: &mut GraphPattern| self.walk(p, false);
        let expression = |e: &mut Expression| self.walk_expression(e);
        if matches!(pattern, Bgp { .. } | Path { .. } | Project { .. } | Group { .. }) {
            pattern.on_in_scope_variable(|v| self.note(v));
        }
        let insert = match pattern {
            Bgp { patterns } => {
                if let Some(blanks) = self.blank_patterns {
                    let mut blanks = blanks.borrow_mut();
                    for triple in patterns.iter_mut() {
                        blanks.lower(&mut triple.subject);
                        blanks.lower(&mut triple.object);
                    }
                }
                if !self.property_declaration
                    && patterns
                        .iter()
                        .any(|t| matches!(&t.predicate, NamedNodePattern::Variable(v) if v.as_str() == "PATH"))
                {
                    let path = self.path.ok_or_else(|| invalid("$PATH requires a property shape"))?;
                    let mut triples = Vec::new();
                    let mut paths = Vec::new();
                    for t in std::mem::take(patterns) {
                        if matches!(&t.predicate, NamedNodePattern::Variable(v) if v.as_str() == "PATH") {
                            paths.push(Path {
                                subject: t.subject,
                                path: path.clone(),
                                object: t.object,
                            });
                        } else {
                            triples.push(t);
                        }
                    }
                    *pattern = paths.into_iter().fold(Bgp { patterns: triples }, |a, b| Join {
                        left: Box::new(a),
                        right: Box::new(b),
                    });
                }
                true
            },
            Path { subject, object, .. } => {
                if let Some(blanks) = self.blank_patterns {
                    let mut blanks = blanks.borrow_mut();
                    blanks.lower(subject);
                    blanks.lower(object);
                }
                true
            },
            Graph { name, inner } => {
                visit(inner)?;
                if let NamedNodePattern::Variable(name) = name {
                    self.note(name);
                    true
                } else {
                    false
                }
            },
            Join { left, right } | Union { left, right } => {
                visit(left)?;
                visit(right)?;
                false
            },
            LeftJoin {
                left,
                right,
                expression: condition,
            } => {
                visit(left)?;
                visit(right)?;
                if let Some(condition) = condition {
                    expression(condition)?;
                }
                false
            },
            Minus { .. } | Service { .. } => {
                return Err(invalid("MINUS and SERVICE are excluded by SHACL"));
            },
            Values { variables, .. } => {
                if self.edition == ShaclEdition::V1_0 {
                    return Err(invalid("VALUES is excluded by SHACL 1.0"));
                }
                for variable in variables {
                    self.note(variable);
                    if self.potentially_prebound(variable) {
                        return Err(invalid("VALUES mentions a potentially pre-bound variable"));
                    }
                }
                false
            },
            Filter { expr, inner } => {
                expression(expr)?;
                visit(inner)?;
                false
            },
            Extend {
                inner,
                variable,
                expression: expr,
            } => {
                self.note(variable);
                if self.potentially_prebound(variable) {
                    return Err(invalid("AS rebinds a potentially pre-bound variable"));
                }
                expression(expr)?;
                visit(inner)?;
                false
            },
            Project { inner, variables } => {
                if outer {
                    if self.select_query && !variables.iter().any(|v| v.as_str() == "this") {
                        return Err(invalid("SELECT must project the variable this"));
                    }
                } else if self.edition == ShaclEdition::V1_0
                    && self
                        .required
                        .iter()
                        .any(|name| !variables.iter().any(|v| v.as_str() == *name))
                {
                    return Err(invalid(
                        "SHACL 1.0 excludes a subquery that omits a potentially pre-bound variable",
                    ));
                }
                visit(inner)?;
                false
            },
            Distinct { inner } | Reduced { inner } | Slice { inner, .. } => {
                self.walk(inner, outer)?;
                false
            },
            OrderBy {
                inner,
                expression: order,
            } => {
                for OrderExpression::Asc(e) | OrderExpression::Desc(e) in order {
                    expression(e)?;
                }
                self.walk(inner, outer)?;
                false
            },
            Group { inner, aggregates, .. } => {
                for (_, agg) in aggregates {
                    if let AggregateExpression::FunctionCall { expr, .. } = agg {
                        expression(expr)?;
                    }
                }
                visit(inner)?;
                false
            },
            // Parser extensions can be enabled through Cargo feature unification.
            #[allow(unreachable_patterns)]
            _ => return Err(invalid("graph operator outside SPARQL 1.1")),
        };
        if insert && let Some(table) = self.table {
            let original = std::mem::take(pattern);
            *pattern = Join {
                left: Box::new(original),
                right: Box::new(table.clone()),
            };
        }
        Ok(())
    }

    fn walk_expression(&self, expr: &mut Expression) -> Result<(), ValidationError> {
        use Expression::*;
        let visit = |e: &mut Expression| self.walk_expression(e);
        match expr {
            Exists(inner) => self.walk(inner, false)?,
            Or(a, b)
            | And(a, b)
            | Equal(a, b)
            | SameTerm(a, b)
            | Greater(a, b)
            | GreaterOrEqual(a, b)
            | Less(a, b)
            | LessOrEqual(a, b)
            | Add(a, b)
            | Subtract(a, b)
            | Multiply(a, b)
            | Divide(a, b) => {
                visit(a)?;
                visit(b)?;
            },
            UnaryPlus(e) | UnaryMinus(e) | Not(e) => visit(e)?,
            In(first, rest) => {
                visit(first)?;
                for e in rest {
                    visit(e)?;
                }
            },
            If(a, b, c) => {
                visit(a)?;
                visit(b)?;
                visit(c)?;
            },
            FunctionCall(_, args) | Coalesce(args) => {
                for e in args {
                    visit(e)?;
                }
            },
            Variable(v) | Bound(v) => self.note(v),
            NamedNode(_) | Literal(_) => {},
        }
        Ok(())
    }
}

fn property_path(path: &SHACLPath) -> Result<PropertyPathExpression, ValidationError> {
    use PropertyPathExpression as P;
    Ok(match path {
        SHACLPath::Predicate { pred } => P::NamedNode(pred.named_node().clone()),
        SHACLPath::Alternative { paths } | SHACLPath::Sequence { paths } => {
            let mut items = paths.iter().map(property_path);
            let first = items.next().ok_or_else(|| invalid("empty property path"))??;
            items.try_fold(first, |left, right| {
                Ok::<_, ValidationError>(if matches!(path, SHACLPath::Alternative { .. }) {
                    P::Alternative(Box::new(left), Box::new(right?))
                } else {
                    P::Sequence(Box::new(left), Box::new(right?))
                })
            })?
        },
        SHACLPath::Inverse { path } => P::Reverse(Box::new(property_path(path)?)),
        SHACLPath::ZeroOrMore { path } => P::ZeroOrMore(Box::new(property_path(path)?)),
        SHACLPath::OneOrMore { path } => P::OneOrMore(Box::new(property_path(path)?)),
        SHACLPath::ZeroOrOne { path } => P::ZeroOrOne(Box::new(property_path(path)?)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fallback_keeps_a_shared_anonymous_path_matcher_hidden() {
        let source = "SELECT * WHERE {
            $this <urn:p>+ _:v . _:v <urn:q> true .
            BIND(false AS ?__rudof_shacl_match_0)
            FILTER(!BOUND(?__rudof_shacl_match_1))
        }";
        let query = PreboundQuery::parse(source, &[], None, false, ShaclEdition::V1_0).unwrap();
        let function = NamedNode::new_unchecked("urn:shacl-test:term");
        let bindings = [
            ("this", BlankNode::new_unchecked("focus").into()),
            ("__rudof_shacl_match_2", oxrdf::Literal::from(true).into()),
        ];
        let text = query.bind_algebra(&bindings, Some(&function)).unwrap().to_string();
        assert_eq!(text.matches("?__rudof_shacl_match_3").count(), 2, "{text}");
        let parsed = SparqlParser::new().parse_query(&text).unwrap();
        let Query::Select {
            pattern: GraphPattern::Project { variables, .. },
            ..
        } = parsed
        else {
            panic!("expected explicit projection: {text}");
        };
        let names: Vec<_> = variables.iter().map(Variable::as_str).collect();
        assert_eq!(names, ["__rudof_shacl_match_0", "this"]);
    }

    #[test]
    fn wildcard_without_the_focus_variable_is_rejected() {
        assert!(accepted("SELECT * WHERE { [] <urn:p> <urn:o> }").is_empty());
        assert_eq!(accepted("ASK { FILTER(isLiteral($value)) }"), ["1.0", "1.2"]);
    }

    /// The editions that accept `query` for a constraint component with the parameter `lang`.
    fn accepted(query: &str) -> Vec<String> {
        [ShaclEdition::V1_0, ShaclEdition::V1_2]
            .into_iter()
            .filter(|edition| PreboundQuery::parse(query, &["lang"], None, false, *edition).is_ok())
            .map(|edition| edition.to_string())
            .collect()
    }

    #[test]
    fn only_shacl_1_2_accepts_values_and_a_subquery_that_hides_a_variable() {
        assert_eq!(
            accepted("SELECT $this ?v WHERE { VALUES ?v { 1 } $this <urn:p> ?v }"),
            ["1.2"]
        );
        assert_eq!(
            accepted("SELECT $this ?v WHERE { $this <urn:p> ?v { SELECT ?v WHERE { $this <urn:p> ?v } } }"),
            ["1.2"]
        );
        assert_eq!(
            accepted("SELECT $this WHERE { { SELECT $this $lang WHERE { $this <urn:p> $lang } } }"),
            ["1.0", "1.2"]
        );
    }

    #[test]
    fn both_editions_refuse_to_rebind_a_variable() {
        for query in [
            "SELECT $this WHERE { VALUES $this { <urn:a> } }",
            "SELECT $this WHERE { VALUES (?v $lang) { (1 'en') } $this <urn:p> ?v }",
            "SELECT $this WHERE { $this <urn:p> ?v BIND(?v AS $lang) }",
            "SELECT $this WHERE { $this <urn:p> ?v MINUS { $this <urn:p> 1 } }",
            "SELECT $this WHERE { SERVICE <urn:s> { $this <urn:p> ?v } }",
        ] {
            assert!(accepted(query).is_empty(), "{query}");
        }
    }
}
