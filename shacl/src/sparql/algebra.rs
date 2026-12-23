//! What the passes over the algebra of a query share.

use super::prebind::invalid;
use crate::error::ValidationError;
use rudof_rdf::rdf_core::SHACLPath;
use spargebra::algebra::{AggregateExpression, Expression, GraphPattern, OrderExpression, PropertyPathExpression as P};

/// A part of a graph pattern or of an expression.
pub(super) enum Part<'a> {
    Pattern(&'a mut GraphPattern),
    Expression(&'a mut Expression),
}

impl Part<'_> {
    /// The parts that this one is directly built from.
    pub(super) fn parts(&mut self) -> Vec<Part<'_>> {
        match self {
            Self::Pattern(pattern) => pattern_parts(pattern),
            Self::Expression(expression) => expression_parts(expression),
        }
    }
}

fn pattern_parts(pattern: &mut GraphPattern) -> Vec<Part<'_>> {
    use GraphPattern::*;
    use Part::{Expression as E, Pattern as P};
    match pattern {
        Bgp { .. } | Path { .. } | Values { .. } => Vec::new(),
        Join { left, right } | Union { left, right } | Minus { left, right } | Lateral { left, right } => {
            vec![P(left), P(right)]
        },
        LeftJoin {
            left,
            right,
            expression,
        } => [P(left), P(right)]
            .into_iter()
            .chain(expression.as_mut().map(E))
            .collect(),
        Filter { expr, inner } => vec![E(expr), P(inner)],
        Extend { inner, expression, .. } => vec![E(expression), P(inner)],
        OrderBy { inner, expression } => expression
            .iter_mut()
            .map(|(OrderExpression::Asc(e) | OrderExpression::Desc(e))| E(e))
            .chain([P(inner)])
            .collect(),
        Group { inner, aggregates, .. } => aggregates
            .iter_mut()
            .filter_map(|(_, aggregate)| match aggregate {
                AggregateExpression::FunctionCall { expr, .. } => Some(E(expr)),
                AggregateExpression::CountSolutions { .. } => None,
            })
            .chain([P(inner)])
            .collect(),
        Graph { inner, .. }
        | Service { inner, .. }
        | Project { inner, .. }
        | Distinct { inner }
        | Reduced { inner }
        | Slice { inner, .. } => vec![P(inner)],
    }
}

fn expression_parts(expression: &mut Expression) -> Vec<Part<'_>> {
    use Expression::*;
    use Part::{Expression as E, Pattern as P};
    match expression {
        NamedNode(_) | Literal(_) | Variable(_) | Bound(_) => Vec::new(),
        Exists(pattern) => vec![P(pattern)],
        UnaryPlus(e) | UnaryMinus(e) | Not(e) => vec![E(e)],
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
        | Divide(a, b) => vec![E(a), E(b)],
        If(a, b, c) => vec![E(a), E(b), E(c)],
        In(e, list) => [E(e)].into_iter().chain(list.iter_mut().map(E)).collect(),
        FunctionCall(_, list) | Coalesce(list) => list.iter_mut().map(E).collect(),
    }
}

pub(super) fn property_path(path: &SHACLPath) -> Result<P, ValidationError> {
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
