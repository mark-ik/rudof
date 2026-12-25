//! Validator-side support for [`RecursionSemantics`]: parsing it from a
//! string, and cutting a cyclic `(node, shape)` reference during
//! validation.
//!
//! The [`RecursionSemantics`] type itself lives in [`crate::ir`] because
//! schema compilation needs it too. See that module for the semantics of
//! each variant.

use crate::error::ValidationError;
use crate::ir::{IRShape, RecursionSemantics, ShapeLabelIdx};
use crate::types::MessageMap;
use crate::validator::ConformanceDisallows;
use crate::validator::report::{Evidence, ValidationOutcome, ValidationResult};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::collections::HashMap;
use std::str::FromStr;

impl FromStr for RecursionSemantics {
    type Err = ValidationError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "none" => Ok(Self::None),
            // `cautious`/`brave` are the names used up to 0.3.26, kept as aliases.
            "lfp" | "cautious" => Ok(Self::Lfp),
            "gfp" | "brave" => Ok(Self::Gfp),
            other => Err(Self::Err::UnsupportedMode(other.to_owned())),
        }
    }
}

/// The outcome of a pair of which only that it does not conform is known.
pub(crate) fn failed_outcome(shape: &IRShape, node: &Object, disallows: &ConformanceDisallows) -> ValidationOutcome {
    let component = Object::iri(ShaclVocab::sh_node_constraint_component());
    let violation =
        ValidationResult::new(node.clone(), component, disallows.most_severe()).with_source(Some(shape.id().clone()));
    ValidationOutcome::from_violation(violation)
}

/// Marker "constraint component" used to tag the [`Evidence`]/[`ValidationResult`]
/// synthesized when a recursive shape reference is cut. Not a real SHACL
/// vocabulary term — the SHACL Recommendation doesn't define recursive-shape
/// semantics — so this is a rudof-local marker rather than something minted
/// under the `sh:` namespace.
fn recursion_constraint_component() -> Object {
    Object::iri(IriS::new_unchecked(
        "https://rudof-project.github.io/rudof/ns/shacl-recursion#RecursiveReference",
    ))
}

/// Cuts a cyclic reference to `(node, shape)`, returning the outcome assumed
/// under `semantics` instead of recursing further.
///
/// A schema compiled with [`RecursionSemantics::None`] never has a cycle to
/// cut in the first place (compilation rejects it first — see
/// `IRSchema::compile_with_recursion`), so this should never actually be
/// called with `None`. It's handled the same as `Lfp` regardless, so
/// that reusing an already-compiled cyclic schema under a config that was
/// changed to `None` afterwards degrades safely instead of panicking.
pub(crate) fn cut_outcome(
    semantics: RecursionSemantics,
    shape: &IRShape,
    node: &Object,
    disallows: &ConformanceDisallows,
) -> ValidationOutcome {
    let component = recursion_constraint_component();
    match semantics {
        RecursionSemantics::Gfp => {
            let evidence = Evidence::new(node.clone(), component).with_source(Some(shape.id().clone()));
            ValidationOutcome::from_evidence(evidence)
        },
        RecursionSemantics::Lfp | RecursionSemantics::None => {
            let msg = format!(
                "Recursive reference to shape {} for node {node} assumed non-conformant (LFP semantics)",
                shape.id()
            );
            // Not the severity of the shape, with which the node may conform
            let violation = ValidationResult::new(node.clone(), component, disallows.most_severe())
                .with_message(MessageMap::from(msg))
                .with_source(Some(shape.id().clone()));
            ValidationOutcome::from_violation(violation)
        },
    }
}

/// A node, and the shape that it is validated against.
pub(crate) type Pair = (Object, ShapeLabelIdx);

/// The pairs that an engine is validating, each one inside of the one before it, and the outcomes
/// that still depend on how one of these pairs ends.
///
/// An outcome that was found with an assumed one stays out of the engine's cache until the
/// assumption has proved right. If it was wrong, the outcome is forgotten, and the pair is validated
/// again when it is needed.
///
/// The results of a target and of its property shapes are in the report. Of any other pair, only
/// whether it conforms counts, so its results can lack those of an assumed outcome. Then the cache
/// does not have the outcome either, but `sure` does.
///
/// So a report does not depend on the order of validation, except for what its results have as
/// `sh:detail`, and for results that come through a circle of `sh:property`.
#[derive(Debug, Default)]
pub struct Recursion {
    frames: Vec<Frame>,
    /// The frame of each pair that is being validated.
    open: HashMap<Pair, usize>,
    /// What an assumed outcome says, which is the same for all pairs.
    assumed_to_conform: bool,
    unsettled: Vec<Unsettled>,
    /// Where each pair is in `unsettled`.
    places: HashMap<Pair, usize>,
    /// Where a group in `unsettled` begins, and the lowest frame that its outcomes rely on. Groups
    /// that begin past the end are left over.
    groups: Vec<(usize, usize)>,
    /// Outcomes that surely tell whether a pair conforms, but perhaps not with the right results.
    sure: HashMap<Pair, ValidationOutcome>,
    in_property: bool,
}

#[derive(Debug)]
struct Unsettled {
    pair: Pair,
    outcome: ValidationOutcome,
    lacks_results: bool,
}

#[derive(Debug)]
struct Frame {
    /// `None` for several nodes at once, which are not in each other's way.
    pair: Option<Pair>,
    /// Whether it is a property shape of the frame before it.
    in_property: bool,
    /// Whether its results are in the report.
    for_results: bool,
    /// Whether results from a property shape are missing.
    lacks_results: bool,
    /// Whether the outcome of the pair was assumed.
    assumed: bool,
    /// The lowest frame whose pair has an assumed outcome that this one relies on.
    relies_on: usize,
    /// The same for the unsettled outcomes that were found on the way.
    inside: usize,
    /// How many unsettled outcomes there were before it.
    before: usize,
}

impl Recursion {
    pub(crate) fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Says that the next pair is a property shape of the last one, which takes over its results.
    pub(crate) fn go_into_property(&mut self) {
        self.in_property = true;
    }

    /// Whether it is so for the pair that is validated now.
    pub(crate) fn is_in_property(&mut self) -> bool {
        std::mem::take(&mut self.in_property)
    }

    /// Whether the results of the next pair are in the report, and not only whether it conforms.
    pub(crate) fn is_for_results(&self, in_property: bool) -> bool {
        self.frames.last().is_none_or(|last| last.for_results && in_property)
    }

    pub(crate) fn enter(&mut self, pair: Option<Pair>, in_property: bool) {
        if let Some(pair) = &pair {
            self.open.insert(pair.clone(), self.frames.len());
        }
        self.frames.push(Frame {
            pair,
            in_property,
            for_results: self.is_for_results(in_property),
            lacks_results: false,
            assumed: false,
            relies_on: usize::MAX,
            inside: usize::MAX,
            before: self.unsettled.len(),
        });
    }

    pub(crate) fn is_open(&self, pair: &Pair) -> bool {
        self.open.contains_key(pair)
    }

    /// Takes note of the outcome that is assumed for an open pair.
    pub(crate) fn assume(&mut self, pair: &Pair, conforms: bool, in_property: bool) {
        let frame = self.open[pair];
        self.assumed_to_conform = conforms;
        self.frames[frame].assumed = true;
        self.rely_on(frame);
        self.take_over(in_property);
    }

    fn rely_on(&mut self, frame: usize) {
        if let Some(last) = self.frames.last_mut() {
            last.relies_on = last.relies_on.min(frame);
        }
    }

    /// Notes that the last frame takes over an outcome that can lack results.
    fn take_over(&mut self, in_property: bool) {
        if let Some(last) = self.frames.last_mut() {
            last.lacks_results |= in_property;
        }
    }

    /// The outcome of a pair that the engine's cache does not have.
    pub(crate) fn known(&mut self, pair: &Pair, in_property: bool) -> Option<ValidationOutcome> {
        let for_results = self.is_for_results(in_property);
        if (!for_results || self.is_open(pair))
            && let Some(outcome) = self.sure.get(pair)
        {
            let outcome = outcome.clone();
            self.take_over(in_property);
            return Some(outcome);
        }
        let place = *self.places.get(pair)?;
        let Unsettled {
            outcome, lacks_results, ..
        } = &self.unsettled[place];
        if for_results && *lacks_results {
            return None;
        }
        let (outcome, lacks_results) = (outcome.clone(), *lacks_results);
        self.take_over(in_property && lacks_results);
        let after = self.groups.partition_point(|(start, _)| *start <= place);
        self.rely_on(self.groups[after - 1].1);
        Some(outcome)
    }

    /// Ends the last frame. Takes the outcomes of its nodes, each with whether the node conforms,
    /// and returns the ones that are settled now, or `None` if the pair has to be validated again
    /// for its results.
    pub(crate) fn exit(
        &mut self,
        outcomes: Vec<(Pair, ValidationOutcome, bool)>,
    ) -> Option<Vec<(Pair, ValidationOutcome)>> {
        let mut settled = Vec::new();
        let Some(frame) = self.close() else {
            return Some(settled);
        };
        let open = self.frames.len();
        let mut inside = frame.inside;
        for (pair, outcome, conforms) in outcomes {
            // Recursion is positive, so what is not as assumed for others stays so if they are not either
            let sure = conforms != self.assumed_to_conform;
            let was_wrong = sure && frame.assumed;
            if was_wrong {
                self.take(frame.before);
                inside = usize::MAX;
            }
            let is_settled = frame.relies_on >= open && !was_wrong;
            // In the report, only a circle of `sh:property` can lack results
            let mut lacks_results = frame.lacks_results && !frame.for_results;
            if (is_settled && !lacks_results) || (sure && conforms && outcome.violations().is_empty()) {
                settled.push((pair, outcome));
                continue;
            }
            if was_wrong || (!frame.for_results && (sure || is_settled)) {
                self.sure.insert(pair, outcome);
                if frame.for_results {
                    return None;
                }
                lacks_results = true;
            } else {
                self.places.insert(pair.clone(), self.unsettled.len());
                self.unsettled.push(Unsettled {
                    pair,
                    outcome,
                    lacks_results,
                });
                self.rely_on(frame.relies_on);
                inside = inside.min(frame.relies_on);
            }
            self.take_over(frame.in_property && lacks_results);
        }
        if inside >= open {
            for it in self.take(frame.before) {
                if it.lacks_results {
                    self.sure.insert(it.pair, it.outcome);
                } else {
                    settled.push((it.pair, it.outcome));
                }
            }
        } else if self.unsettled.len() > frame.before {
            let groups = self.groups.partition_point(|(start, _)| *start < frame.before);
            self.groups.truncate(groups);
            self.groups.push((frame.before, inside));
        }
        if let Some(last) = self.frames.last_mut() {
            last.inside = last.inside.min(inside);
        }
        Some(settled)
    }

    /// Ends the frames above a depth, after an error or for a node that a condition leaves out.
    pub(crate) fn abandon(&mut self, depth: usize) {
        while self.frames.len() > depth
            && let Some(frame) = self.close()
        {
            self.take(frame.before);
        }
    }

    fn close(&mut self) -> Option<Frame> {
        let frame = self.frames.pop()?;
        if let Some(pair) = &frame.pair {
            self.open.remove(pair);
        }
        Some(frame)
    }

    /// Takes out the unsettled outcomes that are not among the first ones.
    fn take(&mut self, before: usize) -> Vec<Unsettled> {
        let taken = self.unsettled.split_off(before);
        for it in &taken {
            self.places.remove(&it.pair);
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_str_accepts_names_and_legacy_aliases() {
        assert_eq!("none".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::None);
        assert_eq!("lfp".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::Lfp);
        assert_eq!("LFP".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::Lfp);
        assert_eq!("gfp".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::Gfp);
        assert_eq!("GFP".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::Gfp);
        assert_eq!(
            "cautious".parse::<RecursionSemantics>().unwrap(),
            RecursionSemantics::Lfp
        );
        assert_eq!("brave".parse::<RecursionSemantics>().unwrap(), RecursionSemantics::Gfp);
        assert!("other".parse::<RecursionSemantics>().is_err());
    }

    /// `sh:someValue` goes on after an error.
    #[test]
    fn what_was_found_before_an_error_is_forgotten() {
        let [a, b, c] = ["a", "b", "c"].map(|node| {
            let node = Object::iri(IriS::new_unchecked(node));
            (node, ShapeLabelIdx::default())
        });
        let mut recursion = Recursion::default();
        recursion.enter(Some(a), false);
        recursion.enter(Some(b.clone()), false);
        recursion.enter(Some(c.clone()), false);
        recursion.assume(&b, false, false);
        let settled = recursion.exit(vec![(c.clone(), ValidationOutcome::new(), false)]);
        assert!(settled.unwrap().is_empty());
        assert!(recursion.known(&c, false).is_some());
        recursion.abandon(1);
        assert!(recursion.known(&c, false).is_none());
    }

    #[test]
    fn display_round_trips_through_from_str() {
        for s in [
            RecursionSemantics::None,
            RecursionSemantics::Lfp,
            RecursionSemantics::Gfp,
        ] {
            assert_eq!(s.to_string().parse::<RecursionSemantics>().unwrap(), s);
        }
    }
}
