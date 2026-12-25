//! EXTENDS and ABSTRACT, next to trying every way that their definition allows
//! (<https://shexspec.github.io/spec/#shapes-and-TEs>): the arcs of a node are divided among the shape, all the shapes
//! that it extends, and those that `EXTRA` or an open shape leaves out. What is after the `AND` of an extended shape
//! sees what that one got, with what the shapes got that it extends itself. A node has a shape if it conforms to its
//! declaration, or to one that extends it, and `ABSTRACT` leaves out the declaration itself.

use proptest::collection::{btree_set, vec};
use proptest::option;
use proptest::prelude::*;
use proptest::sample::select;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};
use shex_ast::ir::shape_label::ShapeLabel;
use shex_ast::ir::{map_state::MapState, schema_ir::SchemaIR, semantic_actions_registry::SemanticActionsRegistry};
use shex_ast::{Node, ResolveMethod, SchemaIRError, ShExParser, ir::ast2ir::AST2IR};
use shex_validation::{Engine, ValidatorConfig};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::{self, Display, Formatter};

/// A predicate and a value: 0 is `<x>`, which has all the arcs, and the others are numbers, which have none.
type Arc = (char, u8);
type Times = (usize, Option<usize>);

#[derive(Clone, Debug)]
enum Value {
    Any,
    One(BTreeSet<u8>),
    /// A reference with this many NOTs before it.
    Has {
        nots: usize,
        shape: usize,
    },
}

#[derive(Clone, Debug)]
enum Part {
    Arc {
        predicate: char,
        value: Value,
        times: Times,
    },
    Group {
        all: bool,
        parts: Vec<Part>,
        times: Times,
    },
}

#[derive(Clone, Debug)]
struct Shape {
    closed: bool,
    extra: BTreeSet<char>,
    part: Option<Part>,
    extends: BTreeSet<usize>,
}

#[derive(Clone, Debug)]
enum Expression {
    Shape(Shape),
    Has(usize),
    IsIri(bool),
    Not(Box<Expression>),
    And(Vec<Expression>),
    Or(Vec<Expression>),
}

#[derive(Clone, Debug)]
struct Declaration {
    is_abstract: bool,
    shape: Shape,
    more: Option<Expression>,
}

/// `<S0>`, `<S1>` …
type Schema = Vec<Declaration>;

fn list<T: ToString>(items: impl IntoIterator<Item = T>, between: &str) -> String {
    let items = items.into_iter().map(|it| it.to_string());
    items.collect::<Vec<_>>().join(between)
}

struct Card(Times);

impl Display for Card {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            (1, Some(1)) => Ok(()),
            (min, Some(max)) => write!(f, " {{{min},{max}}}"),
            (min, None) => write!(f, " {{{min},*}}"),
        }
    }
}

struct Name(u8);

impl Display for Name {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => write!(f, "<x>"),
            number => write!(f, "{number}"),
        }
    }
}

impl Display for Part {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let times = match self {
            Part::Arc {
                predicate,
                value,
                times,
            } => {
                match value {
                    Value::Any => write!(f, "<{predicate}> ."),
                    Value::One(values) => {
                        write!(f, "<{predicate}> [ {} ]", list(values.iter().map(|it| Name(*it)), " "))
                    },
                    Value::Has { nots, shape } => {
                        let (start, end) = ("( NOT ".repeat(*nots), " )".repeat(*nots));
                        write!(f, "<{predicate}> {start}@<S{shape}>{end}")
                    },
                }?;
                times
            },
            Part::Group { all, parts, times } => {
                write!(f, "( {} )", list(parts, if *all { " ; " } else { " | " }))?;
                times
            },
        };
        write!(f, "{}", Card(*times))
    }
}

impl Display for Shape {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.extends.iter().try_for_each(|it| write!(f, "EXTENDS @<S{it}> "))?;
        if self.closed {
            write!(f, "CLOSED ")?;
        }
        self.extra.iter().try_for_each(|it| write!(f, "EXTRA <{it}> "))?;
        write!(f, "{{ {} }}", list(&self.part, ""))
    }
}

impl Display for Expression {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Expression::Shape(shape) => write!(f, "{shape}"),
            Expression::Has(shape) => write!(f, "@<S{shape}>"),
            Expression::IsIri(is) => write!(f, "{}", if *is { "IRI" } else { "LITERAL" }),
            Expression::Not(inner) => write!(f, "NOT ( {inner} )"),
            Expression::And(inner) => write!(f, "( {} )", list(inner, " AND ")),
            Expression::Or(inner) => write!(f, "( {} )", list(inner, " OR ")),
        }
    }
}

fn text(schema: &Schema) -> String {
    let one = |(number, it): (usize, &Declaration)| {
        let start = if it.is_abstract { "ABSTRACT " } else { "" };
        let more = it.more.as_ref().map(|more| format!(" AND {more}"));
        format!("{start}<S{number}> {}{}", it.shape, more.unwrap_or_default())
    };
    list(schema.iter().enumerate().map(one), "\n")
}

/// Calls `test` with each way to put some of the arcs on one side and the rest on the other, until one is good.
fn some_split(arcs: &[Arc], mut test: impl FnMut(&[Arc], &[Arc]) -> bool) -> bool {
    (0..1_u32 << arcs.len()).any(|chosen| {
        let is_chosen = |at: usize| chosen & (1 << at) != 0;
        let side = |wanted: bool| -> Vec<Arc> {
            let at = (0..arcs.len()).filter(|at| is_chosen(*at) == wanted);
            at.map(|at| arcs[at]).collect()
        };
        test(&side(true), &side(false))
    })
}

impl Part {
    fn mentions(&self, predicate: char) -> bool {
        match self {
            Part::Arc { predicate: own, .. } => *own == predicate,
            Part::Group { parts, .. } => parts.iter().any(|part| part.mentions(predicate)),
        }
    }

    /// The shapes that values need to have or not to have, each with its predicate
    fn needs(&self) -> Vec<(char, bool, usize)> {
        match self {
            Part::Arc {
                predicate,
                value: Value::Has { nots, shape },
                ..
            } => vec![(*predicate, nots % 2 == 0, *shape)],
            Part::Arc { .. } => Vec::new(),
            Part::Group { parts, .. } => parts.iter().flat_map(Part::needs).collect(),
        }
    }
}

/// The shapes that this one extends, and all those that they extend.
fn extended(schema: &Schema, shape: &Shape) -> BTreeSet<usize> {
    let mut all = shape.extends.clone();
    for one in &shape.extends {
        all.extend(extended(schema, &schema[*one].shape));
    }
    all
}

/// What an expression sees of a node: its arcs, and those that were divided further out and aren't about it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    arcs: Vec<Arc>,
    others: Vec<Arc>,
}

struct Subject<'a> {
    schema: &'a Schema,
    is_iri: bool,
    arcs: Vec<Arc>,
    /// The shapes that it has
    has: Vec<bool>,
    /// The shapes that a number has
    numbers: &'a [bool],
    under_way: RefCell<Vec<(usize, Seen)>>,
}

impl Subject<'_> {
    fn accepts(&self, part: &Part, arc: Arc) -> bool {
        match part {
            Part::Arc { predicate, value, .. } => {
                *predicate == arc.0
                    && match value {
                        Value::Any => true,
                        Value::One(values) => values.contains(&arc.1),
                        Value::Has { nots, shape } => {
                            let has = if arc.1 == 0 { &self.has } else { self.numbers };
                            has[*shape] == (nots % 2 == 0)
                        },
                    }
            },
            Part::Group { parts, .. } => parts.iter().any(|part| self.accepts(part, arc)),
        }
    }

    fn matches(&self, part: &Part, arcs: &[Arc]) -> bool {
        match part {
            Part::Arc { times: (min, max), .. } => {
                arcs.iter().all(|arc| self.accepts(part, *arc))
                    && arcs.len() >= *min
                    && max.is_none_or(|max| arcs.len() <= max)
            },
            Part::Group { all, parts, times } => self.many_times(*all, parts, *times, arcs),
        }
    }

    fn once(&self, all: bool, parts: &[Part], arcs: &[Arc]) -> bool {
        match parts {
            parts if !all => parts.iter().any(|part| self.matches(part, arcs)),
            [] => arcs.is_empty(),
            [first, rest @ ..] => some_split(arcs, |some, others| {
                self.matches(first, some) && self.once(true, rest, others)
            }),
        }
    }

    fn many_times(&self, all: bool, parts: &[Part], (min, max): Times, arcs: &[Arc]) -> bool {
        if arcs.is_empty() {
            return min == 0 || (max != Some(0) && self.once(all, parts, arcs));
        }
        let fewer = (min.saturating_sub(1), max.map(|max| max.saturating_sub(1)));
        max != Some(0)
            && some_split(arcs, |some, others| {
                !some.is_empty() && self.once(all, parts, some) && self.many_times(all, parts, fewer, others)
            })
    }

    fn conforms(&self, shape: &Shape, seen: &Seen) -> bool {
        let parents: Vec<_> = extended(self.schema, shape).into_iter().collect();
        let theirs = parents.iter().map(|it| self.schema[*it].shape.part.as_ref());
        let parts: Vec<_> = theirs.chain([shape.part.as_ref()]).collect();
        let is_about = |arc: &Arc| parts.iter().flatten().any(|part| part.mentions(arc.0));
        let (arcs, others): (Vec<Arc>, Vec<Arc>) = seen.arcs.iter().chain(&seen.others).partition(|arc| is_about(arc));
        if shape.closed && !seen.arcs.iter().all(is_about) {
            return false;
        }
        let left_out = parts.len();
        let may_be_left_out =
            |arc: Arc| shape.extra.contains(&arc.0) && !parts.iter().flatten().any(|part| self.accepts(part, arc));
        let mut places = vec![0; arcs.len()];
        loop {
            let of = |wanted: &dyn Fn(usize) -> bool| -> Vec<Arc> {
                let given = arcs.iter().zip(&places).filter(|(_, place)| wanted(**place));
                given.map(|(arc, _)| *arc).collect()
            };
            let good = parts.iter().enumerate().all(|(at, part)| {
                let own = of(&|place| place == at);
                part.map_or(own.is_empty(), |part| self.matches(part, &own))
            }) && of(&|place| place == left_out).into_iter().all(may_be_left_out)
                && parents.iter().enumerate().all(|(at, parent)| {
                    let parent = &self.schema[*parent];
                    let above = extended(self.schema, &parent.shape);
                    let seen = Seen {
                        arcs: of(&|place| place == at || (place < parents.len() && above.contains(&parents[place]))),
                        others: others.clone(),
                    };
                    parent
                        .more
                        .as_ref()
                        .is_none_or(|more| self.satisfies(more, &seen, true))
                });
            if good {
                return true;
            }
            let Some(next) = places.iter().position(|place| *place < left_out) else {
                return false;
            };
            places[..next].fill(0);
            places[next] += 1;
        }
    }

    fn satisfies(&self, expression: &Expression, seen: &Seen, divided: bool) -> bool {
        match expression {
            Expression::Shape(shape) => self.conforms(shape, seen),
            Expression::Has(shape) if divided => self.declared(*shape, seen, true),
            Expression::Has(shape) => self.has[*shape],
            Expression::IsIri(is) => *is == self.is_iri,
            Expression::Not(inner) => !self.satisfies(inner, seen, divided),
            Expression::And(inner) => inner.iter().all(|it| self.satisfies(it, seen, divided)),
            Expression::Or(inner) => inner.iter().any(|it| self.satisfies(it, seen, divided)),
        }
    }

    /// Whether these arcs conform to a declaration itself. It counts as true where it asks for itself.
    fn declared(&self, number: usize, seen: &Seen, divided: bool) -> bool {
        let question = (number, seen.clone());
        if self.under_way.borrow().contains(&question) {
            return true;
        }
        self.under_way.borrow_mut().push(question);
        let Declaration { shape, more, .. } = &self.schema[number];
        let answer = self.conforms(shape, seen) && more.as_ref().is_none_or(|it| self.satisfies(it, seen, divided));
        self.under_way.borrow_mut().pop();
        answer
    }

    fn has(&self, number: usize) -> bool {
        let all = Seen {
            arcs: self.arcs.clone(),
            others: Vec::new(),
        };
        let mut below = (0..self.schema.len()).filter(|it| below(&self.schema[*it]).contains(&number));
        (!self.schema[number].is_abstract && self.declared(number, &all, false)) || below.any(|it| self.has[it])
    }
}

/// The shapes that a declaration as a whole extends: its own, and those of other shapes that always have to hold.
fn below(declaration: &Declaration) -> BTreeSet<usize> {
    fn always(expression: &Expression) -> BTreeSet<usize> {
        match expression {
            Expression::Shape(shape) => shape.extends.clone(),
            Expression::And(inner) => inner.iter().flat_map(always).collect(),
            _ => BTreeSet::new(),
        }
    }
    let more = declaration.more.iter().flat_map(always);
    more.chain(declaration.shape.extends.iter().copied()).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Need {
    Extends,
    Is,
    IsNot,
    /// An arc is left out if its value doesn't have the shape, which is a kind of negation. The validator allows it.
    Extra,
}

/// What each declaration needs to know, of the same node or of others.
fn needs(schema: &Schema) -> Vec<(usize, Need, usize)> {
    fn of_shape(schema: &Schema, shape: &Shape, is: bool, needs: &mut Vec<(Need, usize)>) {
        let need = |is: bool| if is { Need::Is } else { Need::IsNot };
        needs.extend(shape.extends.iter().map(|it| (Need::Extends, *it)));
        needs.extend(shape.extends.iter().map(|it| (need(is), *it)));
        // A negated reference stays one if there is another NOT around it (5.7.4 in ShEx 2.1)
        needs.extend(
            shape
                .part
                .iter()
                .flat_map(Part::needs)
                .map(|(_, has, it)| (need(has && is), it)),
        );
        let parents = extended(schema, shape);
        let parts = parents.iter().map(|it| &schema[*it].shape).chain([shape]);
        let parts = parts.flat_map(|it| &it.part).flat_map(Part::needs);
        needs.extend(
            parts
                .filter(|it| shape.extra.contains(&it.0))
                .map(|it| (Need::Extra, it.2)),
        );
    }
    fn of(schema: &Schema, expression: &Expression, is: bool, needs: &mut Vec<(Need, usize)>) {
        match expression {
            Expression::Shape(shape) => of_shape(schema, shape, is, needs),
            Expression::Has(shape) => needs.push((if is { Need::Is } else { Need::IsNot }, *shape)),
            Expression::IsIri(_) => {},
            Expression::Not(inner) => of(schema, inner, !is, needs),
            Expression::And(inner) | Expression::Or(inner) => {
                inner.iter().for_each(|it| of(schema, it, is, needs));
            },
        }
    }
    let mut all = Vec::new();
    for (number, declaration) in schema.iter().enumerate() {
        let mut needs = Vec::new();
        of_shape(schema, &declaration.shape, true, &mut needs);
        declaration.more.iter().for_each(|it| of(schema, it, true, &mut needs));
        all.extend(needs.into_iter().map(|(need, it)| (number, need, it)));
        all.extend(below(declaration).into_iter().map(|it| (it, Need::Is, number)));
    }
    all
}

#[derive(Debug, PartialEq)]
enum Answer {
    /// Shapes that extend themselves
    ExtendsItself,
    /// Shapes that need themselves not to hold
    NotItself,
    Has(Vec<bool>),
}

/// Which shapes `<x>` has with these arcs. None if it isn't defined, because of an EXTRA.
fn expected(schema: &Schema, arcs: &[Arc]) -> Option<Answer> {
    let needs = needs(schema);
    // Whether the second is reached from the first, without going through values where only the same node counts
    let reach = |same_node: bool| {
        let mut reached = vec![vec![false; schema.len()]; schema.len()];
        let of_node = |expression: &Expression| {
            let mut found = BTreeSet::new();
            let mut next = vec![expression];
            while let Some(expression) = next.pop() {
                match expression {
                    Expression::Shape(shape) => found.extend(&shape.extends),
                    Expression::Has(shape) => found.extend([*shape]),
                    Expression::IsIri(_) => {},
                    Expression::Not(inner) => next.push(inner),
                    Expression::And(inner) | Expression::Or(inner) => next.extend(inner),
                }
            }
            found
        };
        for (number, declaration) in schema.iter().enumerate() {
            let own = declaration.more.iter().flat_map(of_node);
            own.chain(declaration.shape.extends.iter().copied())
                .for_each(|it| reached[number][it] = true);
        }
        if !same_node {
            needs.iter().for_each(|(from, _, to)| reached[*from][*to] = true);
        }
        for through in 0..schema.len() {
            for from in 0..schema.len() {
                for to in 0..schema.len() {
                    reached[from][to] |= reached[from][through] && reached[through][to];
                }
            }
        }
        reached
    };
    let circle = |wanted: Need, reached: Vec<Vec<bool>>| {
        let mut wanted = needs.iter().filter(|(_, need, _)| *need == wanted);
        wanted.any(|(from, _, to)| from == to || reached[*to][*from])
    };
    if circle(Need::Extends, reach(true)) {
        return Some(Answer::ExtendsItself);
    }
    if circle(Need::IsNot, reach(false)) {
        return Some(Answer::NotItself);
    }
    if circle(Need::Extra, reach(false)) {
        return None;
    }
    let mut level = vec![0; schema.len()];
    for _ in schema {
        for (from, need, to) in &needs {
            level[*from] = level[*from].max(level[*to] + usize::from(matches!(need, Need::IsNot | Need::Extra)));
        }
    }
    let shapes_of = |is_iri: bool, arcs: &[Arc], numbers: &[bool]| {
        let mut subject = Subject {
            schema,
            is_iri,
            arcs: arcs.to_vec(),
            has: vec![true; schema.len()],
            numbers,
            under_way: RefCell::default(),
        };
        for wanted in 0..=schema.len() {
            while let Some(wrong) =
                (0..schema.len()).find(|it| level[*it] == wanted && subject.has[*it] && !subject.has(*it))
            {
                subject.has[wrong] = false;
            }
        }
        subject.has
    };
    Some(Answer::Has(shapes_of(true, arcs, &shapes_of(false, &[], &[]))))
}

/// What the validator says
fn checked(schema: &Schema, arcs: &[Arc]) -> Answer {
    let base = IriS::new_unchecked("http://a.example/");
    let ast = ShExParser::parse(&text(schema), Some(base.clone()), &base).expect("parse schema");
    let mut ir = SchemaIR::new(SemanticActionsRegistry::default());
    let config = ValidatorConfig::default();
    let mut compiler = AST2IR::new(&ResolveMethod::default(), MapState::default());
    match compiler.compile(&ast, &base, &Some(base.clone()), &mut ir, config.external_resolvers()) {
        Err(e) if matches!(*e, SchemaIRError::ExtendsCycle { .. }) => return Answer::ExtendsItself,
        result => result.expect("compile to IR"),
    }
    if ir.has_neg_cycle() {
        return Answer::NotItself;
    }
    let arcs = arcs
        .iter()
        .map(|(predicate, value)| format!("<x> <{predicate}> {} .", Name(*value)));
    let format = &RDFFormat::Turtle;
    let graph = OxigraphInMemory::from_str(&list(arcs, "\n"), format, Some(base.as_str()), &ReaderMode::Strict)
        .expect("parse graph");
    let node = Node::parse("http://a.example/x", None).expect("parse focus");
    let mut engine = Engine::new(&config);
    let mut has = |number: usize| {
        let label = ShapeLabel::iri(IriS::new_unchecked(&format!("http://a.example/S{number}")));
        let idx = ir.get_shape_label_idx(&label).expect("shape");
        engine.check(&node, &idx, &ir, &graph).expect("check").is_right()
    };
    Answer::Has((0..schema.len()).map(&mut has).collect())
}

fn times() -> impl Strategy<Value = Times> {
    prop_oneof![
        3 => Just((1, Some(1))),
        1 => Just((0, Some(1))),
        2 => Just((0, None)),
        1 => Just((1, None)),
        1 => (0..3_usize, 0..3_usize).prop_map(|(min, more)| (min, Some(min + more))),
    ]
}

/// The strategies up to `settled` give shapes any number, and that one makes it a number that exists.
fn part(with_more: bool) -> impl Strategy<Value = Part> {
    let shapes = u32::from(with_more);
    let value = prop_oneof![
        1 => Just(Value::Any),
        2 => btree_set(0..4_u8, 1..3).prop_map(Value::One),
        shapes => (select(vec![0, 0, 0, 1, 2]), 0..60_usize).prop_map(|(nots, shape)| Value::Has { nots, shape }),
    ];
    let arc = (select(vec!['p', 'p', 'q']), value, times());
    let arc = arc.prop_map(|(predicate, value, times)| Part::Arc {
        predicate,
        value,
        times,
    });
    arc.prop_recursive(2, 5, 3, |inner| {
        (any::<bool>(), vec(inner, 2..4), times()).prop_map(|(all, parts, times)| Part::Group { all, parts, times })
    })
}

fn shape(with_more: bool, extends: impl Strategy<Value = BTreeSet<usize>>) -> impl Strategy<Value = Shape> {
    let extra = btree_set(select(vec!['p', 'q']), 0..2);
    let part = prop_oneof![1 => Just(None), 4 => part(with_more).prop_map(Some)];
    (any::<bool>(), extra, part, extends).prop_map(|(closed, extra, part, extends)| Shape {
        closed,
        extra,
        part,
        extends,
    })
}

fn expression() -> impl Strategy<Value = Expression> {
    let one = prop_oneof![
        5 => shape(true, Just(BTreeSet::new())).prop_map(Expression::Shape),
        1 => shape(true, btree_set(0..60_usize, 1..3)).prop_map(Expression::Shape),
        2 => (0..60_usize).prop_map(Expression::Has),
        1 => prop::bool::weighted(0.8).prop_map(Expression::IsIri),
    ];
    one.prop_recursive(2, 4, 2, |inner| {
        prop_oneof![
            inner.clone().prop_map(|it| Expression::Not(Box::new(it))),
            vec(inner.clone(), 2..3).prop_map(Expression::And),
            vec(inner, 2..3).prop_map(Expression::Or),
        ]
    })
}

/// A shape only extends those before it, and without `circles` it also only refers to those. None extends another in
/// an `OR` alone, as it then depends on the branch that holds whether the whole counts as one that extends it.
fn settled(mut schema: Schema, circles: bool) -> Schema {
    let count = schema.len();
    let before = |shape: usize, number: usize| {
        if circles {
            Some(shape % count)
        } else {
            shape.checked_rem(number)
        }
    };
    let of_part = |part: &mut Part, number: usize| {
        let mut next = vec![part];
        while let Some(part) = next.pop() {
            match part {
                Part::Arc { value, .. } => {
                    if let Value::Has { nots, shape } = *value {
                        *value = before(shape, number).map_or(Value::Any, |shape| Value::Has { nots, shape });
                    }
                },
                Part::Group { parts, .. } => next.extend(parts),
            }
        }
    };
    let of_shape = |shape: &mut Shape, number: usize, may_extend: bool| {
        shape.part.iter_mut().for_each(|part| of_part(part, number));
        let extends = shape.extends.iter().filter(|_| may_extend);
        shape.extends = extends.filter_map(|it| it.checked_rem(number)).collect();
    };
    for (number, declaration) in schema.iter_mut().enumerate() {
        of_shape(&mut declaration.shape, number, true);
        let mut next: Vec<_> = declaration.more.iter_mut().map(|it| (it, false)).collect();
        while let Some((expression, choice)) = next.pop() {
            match expression {
                Expression::Shape(shape) => of_shape(shape, number, !choice),
                Expression::Has(shape) => {
                    *expression = before(*shape, number).map_or(Expression::IsIri(true), Expression::Has);
                },
                Expression::IsIri(_) => {},
                Expression::Not(inner) => next.push((inner, false)),
                Expression::And(inner) => next.extend(inner.iter_mut().map(|it| (it, choice))),
                Expression::Or(inner) => next.extend(inner.iter_mut().map(|it| (it, true))),
            }
        }
    }
    schema
}

fn schema(with_more: bool) -> impl Strategy<Value = Schema> {
    let more = if with_more {
        option::weighted(0.5, expression()).boxed()
    } else {
        Just(None).boxed()
    };
    let is_abstract = prop::bool::weighted(if with_more { 0.3 } else { 0.0 });
    let declaration = (is_abstract, shape(with_more, btree_set(0..60_usize, 0..3)), more);
    let declaration = declaration.prop_map(|(is_abstract, shape, more)| Declaration {
        is_abstract,
        shape,
        more,
    });
    let circles = prop::bool::weighted(0.3);
    (vec(declaration, 2..5), circles).prop_map(|(schema, circles)| settled(schema, circles))
}

fn arcs() -> impl Strategy<Value = Vec<Arc>> {
    let arc = (select(vec!['p', 'p', 'p', 'q', 'r']), 0..5_u8);
    btree_set(arc, 0..5).prop_map(|arcs| arcs.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ProptestConfig {
        let cases = std::env::var("CASES").map_or(300, |cases| cases.parse().unwrap());
        ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::with_cases(cases)
        }
    }

    fn compare(schema: &Schema, arcs: &[Arc]) -> Result<(), TestCaseError> {
        if let Some(expected) = expected(schema, arcs) {
            prop_assert_eq!(checked(schema, arcs), expected, "{:?}\n{}", arcs, text(schema));
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(config())]

        #[test]
        fn shapes_that_extend_others(schema in schema(false), arcs in arcs()) {
            compare(&schema, &arcs)?;
        }

        #[test]
        fn declarations_that_say_more_than_their_shape(schema in schema(true), arcs in arcs()) {
            compare(&schema, &arcs)?;
        }
    }
}
