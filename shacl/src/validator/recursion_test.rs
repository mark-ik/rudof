//! Whether a node conforms to a recursive shape, compared with a plain computation of the fixpoint.

use crate::ir::IRSchema;
use crate::rdf::ShaclParser;
use crate::types::Severity;
use crate::validator::processor::{DataValidation, ShaclProcessor};
use crate::validator::{RecursionSemantics, ShaclConfig, ShaclValidationMode};
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_impl::ReaderMode;
use sparql_service::RdfData;
use std::collections::BTreeSet;

const PREFIXES: &str = "prefix sh: <http://www.w3.org/ns/shacl#>\nprefix : <http://example.org/>\n";

/// The focus node, shape and value of a result, and its severity.
type Found = ([String; 3], String);

fn results(
    graph: &str,
    semantics: RecursionSemantics,
    mode: ShaclValidationMode,
    disallowed: Option<Severity>,
) -> Vec<Found> {
    let graph = format!("{PREFIXES}{graph}");
    let rdf = RdfData::from_str(&graph, &RDFFormat::Turtle, None, &ReaderMode::Strict).unwrap();
    let schema = ShaclParser::new(rdf.clone()).parse().unwrap();
    let schema = IRSchema::compile_with_recursion(&schema, semantics).unwrap();
    let mut config = ShaclConfig::default().with_recursion_semantics(semantics);
    if let Some(severity) = disallowed {
        config = config.with_conformance_disallows(Some(vec![severity]));
    }
    let mut validator: DataValidation = rdf.into();
    let report = validator.validate(&schema, &mode, &config).unwrap();
    let name = |node: &Object| node.to_string().replace("http://example.org/", "");
    let results = report.results().iter().map(|it| {
        // An assumed result has no value
        let names = [Some(it.focus_node()), it.source(), it.value()];
        let names = names.map(|it| it.map(name).unwrap_or_default());
        (names, it.severity().to_string())
    });
    let mut results: Vec<_> = results.collect();
    results.sort();
    results
}

#[test]
fn a_node_that_was_assumed_to_fail_is_looked_at_again() {
    // :b conforms because :c and :a do. When validation begins at :a or :c, it meets :b with the
    // assumption that one of the two fails.
    let graph = ":S a sh:NodeShape ; sh:targetNode :a, :b, :c ;
          sh:or ( [ sh:path :knows ; sh:someValue :S ] [ sh:path :p ; sh:hasValue 1 ] ) .
        :a :knows :b ; :p 1 . :b :knows :c . :c :knows :a .";
    for _ in 0..50 {
        let results = results(graph, RecursionSemantics::Lfp, ShaclValidationMode::Native, None);
        assert!(results.is_empty(), "{results:?}");
    }
}

#[test]
fn a_report_has_no_assumed_results() {
    // `sh:or` only asks whether :a conforms to :P and :R, so their results can be missing. The report has them.
    let graph = ":T a sh:NodeShape ; sh:targetNode :a ; sh:property :P, :R ;
          sh:or ( [ sh:property [ sh:path :knows ; sh:property :Q ] ] [ sh:property :R ] ) .
        :P sh:path :knows ; sh:node :T ; sh:property :Q .
        :Q sh:path :knows ; sh:node [ sh:property :P ] .
        :R sh:path :knows ; sh:property :P .
        :a :knows :a, :b . :b :knows :a .";
    let expected = [
        ("a P a", 2),
        ("a P b", 2),
        ("a Q a", 3),
        ("a Q b", 3),
        ("a T a", 1),
        ("b P a", 1),
        ("b Q a", 2),
    ];
    let expected: Vec<_> = expected
        .iter()
        .flat_map(|(names, times)| std::iter::repeat_n(names.to_string(), *times))
        .collect();
    let results = results(graph, RecursionSemantics::Lfp, ShaclValidationMode::Native, None);
    let results: Vec<_> = results.iter().map(|(names, _)| names.join(" ")).collect();
    assert_eq!(results, expected);
}

/// Of a shape, what is asked of a node.
#[derive(Clone, Debug)]
enum Rule {
    Marked,
    /// A value of `:knows` conforms to this shape.
    Some(usize),
    /// All of them do.
    All(usize),
    Same(usize),
    Any(Vec<Rule>),
    Both(Vec<Rule>),
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % limit
    }

    fn rule(&mut self, shapes: usize, levels: usize) -> Rule {
        let shape = self.below(shapes);
        match self.below(if levels == 0 { 6 } else { 10 }) {
            0 => Rule::Marked,
            1..=3 => Rule::Some(shape),
            4 => Rule::All(shape),
            5 => Rule::Same(shape),
            6..=8 => Rule::Any((0..2).map(|_| self.rule(shapes, levels - 1)).collect()),
            _ => Rule::Both((0..2).map(|_| self.rule(shapes, levels - 1)).collect()),
        }
    }
}

impl Rule {
    fn turtle(&self) -> String {
        let all = |rules: &[Rule]| -> String { rules.iter().map(|rule| format!("[ {} ] ", rule.turtle())).collect() };
        match self {
            Self::Marked => "sh:property [ sh:path :p ; sh:hasValue 1 ]".into(),
            Self::Some(shape) => format!("sh:property [ sh:path :knows ; sh:someValue :S{shape} ]"),
            Self::All(shape) => format!("sh:property [ sh:path :knows ; sh:node :S{shape} ]"),
            Self::Same(shape) => format!("sh:node :S{shape}"),
            Self::Any(rules) => format!("sh:or ( {})", all(rules)),
            Self::Both(rules) => format!("sh:and ( {})", all(rules)),
        }
    }

    fn holds(&self, node: usize, world: &World, conforming: &[Vec<bool>]) -> bool {
        let mut known = world.knows[node].iter();
        match self {
            Self::Marked => world.marked[node],
            Self::Some(shape) => known.any(|other| conforming[*shape][*other]),
            Self::All(shape) => known.all(|other| conforming[*shape][*other]),
            Self::Same(shape) => conforming[*shape][node],
            Self::Any(rules) => rules.iter().any(|rule| rule.holds(node, world, conforming)),
            Self::Both(rules) => rules.iter().all(|rule| rule.holds(node, world, conforming)),
        }
    }
}

struct World {
    knows: Vec<Vec<usize>>,
    marked: Vec<bool>,
    /// The one that keeps a node from conforming.
    severity: Severity,
}

/// Asks for a shape of all values of `:knows`.
struct Property {
    shape: usize,
    severity: Severity,
}

struct Shape {
    targets: Vec<usize>,
    /// Whether it only is about nodes with a mark.
    condition: bool,
    rule: Rule,
    severity: Severity,
    known: Option<Property>,
    /// The property shape of `known`.
    beyond: Option<Property>,
    /// The shape whose `known` this one has too.
    shares: Option<usize>,
    debug: Option<Rule>,
}

impl Shape {
    fn turtle(&self, at: usize, world: &World) -> String {
        let mut text = format!("sh:severity sh:{} ; sh:node [ {} ]", self.severity, self.rule.turtle());
        if self.condition {
            text += " ; sh:condition [ sh:path :p ; sh:hasValue 1 ]";
        }
        for at in self.known.as_ref().map(|_| at).iter().chain(&self.shares) {
            text += &format!(" ; sh:property :P{at}");
        }
        if let Some(rule) = &self.debug {
            text += &format!(" ; sh:node [ {} ] {{| sh:severity sh:Debug |}}", rule.turtle());
        }
        let property = |name: &str, property: &Option<Property>, more: String| {
            let text = |Property { shape, severity }: &Property| {
                format!("{name} sh:severity sh:{severity} ; sh:path :knows ; sh:node :S{shape}{more} .\n")
            };
            property.as_ref().map(text).unwrap_or_default()
        };
        let inner = self.beyond.as_ref().map(|_| format!(" ; sh:property :Q{at}"));
        let known = property(&format!(":P{at}"), &self.known, inner.unwrap_or_default());
        let beyond = property(&format!(":Q{at}"), &self.beyond, String::new());
        let text = text.replace("[ ", &format!("[ sh:severity sh:{} ; ", world.severity));
        format!(":S{at} {text} .\n{known}{beyond}")
    }

    fn results(&self, at: usize, node: usize, world: &World, conforming: &[Vec<bool>], shapes: &[Self]) -> Vec<Found> {
        let result = |node: usize, shape: String, value: usize, severity: &Severity| {
            ([format!("n{node}"), shape, format!("n{value}")], severity.to_string())
        };
        let mut results = Vec::new();
        if self.condition && !world.marked[node] {
            return results;
        }
        if !self.rule.holds(node, world, conforming) {
            results.push(result(node, format!("S{at}"), node, &self.severity));
        }
        let mut property = |node: usize, name: String, Property { shape, severity }: &Property| {
            let failing = world.knows[node].iter().filter(|other| !conforming[*shape][**other]);
            results.extend(failing.map(|other| result(node, name.clone(), *other, severity)));
        };
        for at in std::iter::once(at).chain(self.shares) {
            if let Some(known) = &shapes[at].known {
                property(node, format!("P{at}"), known);
                if let Some(beyond) = &shapes[at].beyond {
                    let known = world.knows[node].iter();
                    known.for_each(|other| property(*other, format!("Q{at}"), beyond));
                }
            }
        }
        if self
            .debug
            .as_ref()
            .is_some_and(|rule| !rule.holds(node, world, conforming))
        {
            results.push(result(node, format!("S{at}"), node, &Severity::Debug));
        }
        results
    }
}

#[test]
fn random_recursive_shapes_have_the_results_of_the_fixpoint() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut counts = [0, 0];
    let cases = std::env::var("CASES").map_or(200, |cases| cases.parse().unwrap());
    for case in 0..cases {
        let nodes = 2 + random.below(6);
        let world = World {
            knows: (0..nodes)
                .map(|_| {
                    let known: BTreeSet<_> = (0..random.below(4)).map(|_| random.below(nodes)).collect();
                    known.into_iter().collect()
                })
                .collect(),
            marked: (0..nodes).map(|_| random.below(4) == 0).collect(),
            severity: match case % 4 {
                0 => Severity::Warning,
                _ => Severity::Violation,
            },
        };
        let number = 1 + random.below(3);
        let severity = |random: &mut Random| match random.below(4) {
            0 => Severity::Debug,
            _ => world.severity.clone(),
        };
        let property = |random: &mut Random| Property {
            shape: random.below(number),
            severity: severity(random),
        };
        let mut shapes: Vec<_> = (0..number)
            .map(|_| Shape {
                targets: match random.below(2) {
                    0 => vec![random.below(nodes)],
                    _ => (0..nodes).collect(),
                },
                condition: random.below(4) == 0,
                rule: random.rule(number, 2),
                severity: severity(&mut random),
                known: (random.below(3) > 0).then(|| property(&mut random)),
                beyond: (random.below(2) == 0).then(|| property(&mut random)),
                shares: None,
                debug: (random.below(3) == 0).then(|| random.rule(number, 1)),
            })
            .collect();
        for at in 0..number {
            let other = random.below(number);
            let shares = other != at && shapes[other].known.is_some() && random.below(2) == 0;
            shapes[at].shares = shares.then_some(other);
        }
        let mut graph = String::new();
        for (at, shape) in shapes.iter().enumerate() {
            let targets: Vec<_> = shape.targets.iter().map(|node| format!(":n{node}")).collect();
            graph += &format!(":S{at} a sh:NodeShape ; sh:targetNode {} .\n", targets.join(", "));
            graph += &shape.turtle(at, &world);
        }
        for (node, known) in world.knows.iter().enumerate() {
            let marked = if world.marked[node] { "1" } else { "0" };
            graph += &format!(":n{node} :p {marked} .\n");
            for other in known {
                graph += &format!(":n{node} :knows :n{other} .\n");
            }
        }
        let disallowed = (world.severity != Severity::Violation).then(|| world.severity.clone());
        let counts_for = |(_, severity): &Found| *severity == world.severity.to_string();
        for (semantics, first) in [(RecursionSemantics::Lfp, false), (RecursionSemantics::Gfp, true)] {
            let mut conforming = vec![vec![first; nodes]; number];
            loop {
                let next: Vec<Vec<_>> = shapes
                    .iter()
                    .enumerate()
                    .map(|(at, shape)| {
                        let results = |node| shape.results(at, node, &world, &conforming, &shapes);
                        (0..nodes).map(|node| !results(node).iter().any(counts_for)).collect()
                    })
                    .collect();
                if next == conforming {
                    break;
                }
                conforming = next;
            }
            let mut expected = Vec::new();
            for (at, shape) in shapes.iter().enumerate() {
                for node in &shape.targets {
                    counts[usize::from(conforming[at][*node])] += 1;
                    expected.extend(shape.results(at, *node, &world, &conforming, &shapes));
                }
            }
            expected.sort();
            for mode in [ShaclValidationMode::Native, ShaclValidationMode::Sparql] {
                let found = results(&graph, semantics, mode, disallowed.clone());
                assert_eq!(found, expected, "case {case}, {semantics}, {mode:?}\n{graph}");
            }
        }
    }
    assert!(counts.iter().all(|count| *count > cases), "{counts:?}");
}
