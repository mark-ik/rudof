//! A partial bag for each of several expressions, whose numbers change for one symbol at a time.
//!
//! [`Rbe::feasible`] goes through the whole expression. Here each part of an expression keeps what it says of
//! its symbols, so that a change only goes from a symbol up to the root.

use crate::{Cardinality, Max, Rbe};
use core::hash::Hash;
use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::mem::replace;

/// What a part says of its symbols: the functions of the same names in [`crate::feasibility`].
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Says {
    zero: bool,
    fx: bool,
    fi: bool,
    once: bool,
}

/// How many of the parts of a part say so.
#[derive(Clone, Copy, Default)]
struct Count {
    zero: usize,
    fx: usize,
    fi: usize,
    zero_or_fi: usize,
    once: usize,
}

enum Kind {
    Fail,
    Empty,
    Symbol { card: Cardinality, lo: usize, hi: usize },
    And,
    Or,
    Star,
    Plus,
    Repeat(Cardinality),
}

struct Part {
    kind: Kind,
    /// The part that this one is in, and its place there.
    inside: Option<(usize, usize)>,
    parts: Vec<usize>,
    count: Count,
    /// The sum of the places of the parts that have values. If there is one, this is its place.
    occupied: usize,
    says: Says,
}

pub(crate) struct PartialBag<A> {
    /// A part comes before the parts in it. The expressions are the parts of the first one.
    parts: Vec<Part>,
    /// Where a symbol is, after the place of its expression.
    symbols: HashMap<(usize, A), Vec<usize>>,
}

impl<A> PartialBag<A>
where
    A: Hash + Eq + Display + Clone + Debug,
{
    /// The bags without any values.
    pub(crate) fn new(expressions: &[&Rbe<A>]) -> Self {
        let mut parts = vec![Part::new(Kind::And, None, expressions.len())];
        let mut symbols: HashMap<(usize, A), Vec<usize>> = HashMap::new();
        let whole = expressions.iter().enumerate();
        let mut left: Vec<(usize, &Rbe<A>, (usize, usize))> = whole.map(|(at, it)| (at, *it, (0, at))).collect();
        while let Some((expression, part, (outer, place))) = left.pop() {
            let at = parts.len();
            let one = std::slice::from_ref;
            let (kind, inner): (_, &[Rbe<A>]) = match part {
                Rbe::Fail { .. } => (Kind::Fail, &[]),
                Rbe::Empty => (Kind::Empty, &[]),
                Rbe::Symbol { value, card } => {
                    symbols.entry((expression, value.clone())).or_default().push(at);
                    let card = card.clone();
                    (Kind::Symbol { card, lo: 0, hi: 0 }, &[])
                },
                Rbe::And { values } => (Kind::And, values),
                Rbe::Or { values } => (Kind::Or, values),
                Rbe::Star { value } => (Kind::Star, one(value)),
                Rbe::Plus { value } => (Kind::Plus, one(value)),
                Rbe::Repeat { value, card } => (Kind::Repeat(card.clone()), one(value)),
            };
            parts[outer].parts[place] = at;
            left.extend(
                inner
                    .iter()
                    .enumerate()
                    .map(|(place, it)| (expression, it, (at, place))),
            );
            parts.push(Part::new(kind, Some((outer, place)), inner.len()));
        }
        let mut bag = PartialBag { parts, symbols };
        for at in (0..bag.parts.len()).rev() {
            let says = bag.says(at);
            bag.parts[at].says = says;
            if let Some((outer, place)) = bag.parts[at].inside {
                bag.parts[outer].count.change(says, 1);
                if !says.zero {
                    bag.parts[outer].occupied += place;
                }
            }
        }
        bag
    }

    /// Whether each expression is [`Rbe::feasible`] with the numbers that were set.
    pub(crate) fn is_feasible(&self) -> bool {
        self.parts[0].says.fx
    }

    /// `symbol` has at least `lo` values, and at most `hi`.
    pub(crate) fn set(&mut self, symbol: &(usize, A), lo: usize, hi: usize) {
        for number in 0..self.symbols.get(symbol).map_or(0, Vec::len) {
            let at = self.symbols[symbol][number];
            if let Kind::Symbol {
                lo: before, hi: most, ..
            } = &mut self.parts[at].kind
            {
                (*before, *most) = (lo, hi);
            }
            self.update(at);
        }
    }

    fn update(&mut self, mut at: usize) {
        loop {
            let says = self.says(at);
            let part = &mut self.parts[at];
            let before = replace(&mut part.says, says);
            let Some((outer, place)) = part.inside.filter(|_| before != says) else {
                break;
            };
            let outer_part = &mut self.parts[outer];
            outer_part.count.change(says, 1);
            outer_part.count.change(before, usize::MAX);
            match (before.zero, says.zero) {
                (true, false) => outer_part.occupied += place,
                (false, true) => outer_part.occupied -= place,
                _ => {},
            }
            at = outer;
        }
    }

    fn says(&self, at: usize) -> Says {
        let Part {
            kind,
            parts,
            count,
            occupied,
            ..
        } = &self.parts[at];
        let all = |count: usize| count == parts.len();
        let any = |count: usize| count > 0;
        // Of the only part of a repeated group
        let (zero, fx, fi, once) = (any(count.zero), any(count.fx), any(count.fi), any(count.once));
        match kind {
            Kind::Fail => Says {
                zero: true,
                ..Says::default()
            },
            Kind::Empty => Says {
                zero: true,
                fx: true,
                fi: true,
                once: true,
            },
            Kind::Symbol { card, lo, hi } => {
                let enough = *hi >= card.min.value;
                Says {
                    zero: *lo == 0,
                    fx: enough && card.max.greater_or_equal(*lo),
                    fi: enough && (card.max != Max::IntMax(0) || *lo == 0),
                    once: enough,
                }
            },
            Kind::And => Says {
                zero: all(count.zero),
                fx: all(count.fx),
                fi: all(count.fi),
                once: all(count.once),
            },
            Kind::Or => Says {
                zero: all(count.zero),
                fx: match parts.len() - count.zero {
                    0 => any(count.fx),
                    1 => self.parts[parts[*occupied]].says.fx,
                    _ => false,
                },
                fi: all(count.zero_or_fi),
                once: any(count.once),
            },
            Kind::Star => Says {
                zero,
                fx: zero || (fi && once),
                fi: zero || fi,
                once: true,
            },
            Kind::Plus => Says {
                zero,
                fx: fi && once,
                fi: fi && once,
                once,
            },
            Kind::Repeat(card) => {
                let optional = card.min.value == 0;
                let (exactly, iterated) = match card.max {
                    Max::IntMax(0) => (zero, zero),
                    Max::IntMax(1) if optional => (zero || fx, zero || fi),
                    _ if optional => (zero || (fi && once), zero || fi),
                    _ => (fi && once, fi && once),
                };
                Says {
                    zero,
                    fx: exactly,
                    fi: iterated,
                    once: optional || once,
                }
            },
        }
    }
}

impl Part {
    fn new(kind: Kind, inside: Option<(usize, usize)>, parts: usize) -> Self {
        Part {
            kind,
            inside,
            parts: vec![0; parts],
            count: Count::default(),
            occupied: 0,
            says: Says::default(),
        }
    }
}

impl Count {
    /// One part more says so, or one fewer if `by` is `usize::MAX`.
    fn change(&mut self, says: Says, by: usize) {
        let add = |count: &mut usize, says: bool| *count = count.wrapping_add(if says { by } else { 0 });
        add(&mut self.zero, says.zero);
        add(&mut self.fx, says.fx);
        add(&mut self.fi, says.fi);
        add(&mut self.zero_or_fi, says.zero || says.fi);
        add(&mut self.once, says.once);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Min;
    use proptest::collection::vec;
    use proptest::prelude::*;

    fn expression() -> impl Strategy<Value = Rbe<char>> {
        let card = || {
            (0..3usize, prop_oneof![(0..3usize).prop_map(Some), Just(None)]).prop_map(|(min, more)| {
                let max = more.map_or(Max::Unbounded, |more| Max::IntMax(min + more));
                Cardinality::from(Min::from(min), max)
            })
        };
        let symbol = (prop::sample::select(vec!['a', 'b', 'c', 'd']), card());
        let leaf = prop_oneof![
            1 => Just(Rbe::Empty),
            1 => Just(Rbe::Fail { error: crate::deriv_error::DerivError::MkOrValuesFail }),
            12 => symbol.prop_map(|(value, card)| Rbe::Symbol { value, card }),
        ];
        leaf.prop_recursive(4, 24, 4, move |inner| {
            let one = inner.clone().prop_map(Box::new);
            prop_oneof![
                vec(inner.clone(), 0..5).prop_map(|values| Rbe::And { values }),
                vec(inner, 0..5).prop_map(|values| Rbe::Or { values }),
                one.clone().prop_map(|value| Rbe::Star { value }),
                one.clone().prop_map(|value| Rbe::Plus { value }),
                (one, card()).prop_map(|(value, card)| Rbe::Repeat { value, card }),
            ]
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        #[test]
        fn it_is_feasible_when_the_expressions_say_so(
            expressions in vec(expression(), 0..3),
            changes in vec(
                (0..3usize, prop::sample::select(vec!['a', 'b', 'c', 'd', 'e']), 0..4usize, 0..4usize),
                0..12,
            ),
        ) {
            let mut bag = PartialBag::new(&expressions.iter().collect::<Vec<_>>());
            let mut numbers: [(HashMap<char, usize>, HashMap<char, usize>); 3] = Default::default();
            let feasible = |numbers: &[(HashMap<char, usize>, HashMap<char, usize>)]| {
                expressions.iter().zip(numbers).all(|(it, (lo, hi))| it.feasible(lo, hi))
            };
            prop_assert_eq!(bag.is_feasible(), feasible(&numbers));
            for (at, symbol, least, more) in changes {
                numbers[at].0.insert(symbol, least);
                numbers[at].1.insert(symbol, least + more);
                bag.set(&(at, symbol), least, least + more);
                prop_assert_eq!(bag.is_feasible(), feasible(&numbers), "{:?}", numbers);
            }
        }
    }
}
