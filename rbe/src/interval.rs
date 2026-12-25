use crate::Max;
use serde::{Deserialize, Serialize};
use std::fmt::Display;
// use tracing::trace;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Interval {
    pub n: Max,
    pub m: Max,
}

impl Interval {
    /// Creates a new interval with the given lower bound n and upper bound m.
    pub fn new(n: Max, m: Max) -> Self {
        Interval { n, m }
    }

    pub fn fail() -> Self {
        Interval {
            n: Max::IntMax(1),
            m: Max::IntMax(0),
        }
    }

    pub fn zero_any() -> Self {
        Interval {
            n: Max::IntMax(0),
            m: Max::Unbounded,
        }
    }

    pub fn zero_zero() -> Self {
        Interval {
            n: Max::IntMax(0),
            m: Max::IntMax(0),
        }
    }

    pub fn one_any() -> Self {
        Interval {
            n: Max::IntMax(1),
            m: Max::Unbounded,
        }
    }

    /// Returns true if the interval is empty. An interval [n, m] is empty if n is greater than m,
    /// or if n is Unbounded (no finite value can satisfy t >= Unbounded).
    pub fn is_empty(&self) -> bool {
        matches!(self.n, Max::Unbounded) || self.n.greater_than(&self.m)
    }

    /// Returns true if the interval contains the value v: n <= v <= m.
    pub fn contains(&self, v: usize) -> bool {
        let lower_ok = match &self.n {
            Max::Unbounded => false,
            Max::IntMax(n) => v >= *n,
        };
        lower_ok && self.m.greater_or_equal(v)
    }

    /// Returns the intersection of two intervals. The intersection of two intervals [n1, m1] and [n2, m2] is defined as the largest interval that is contained in both intervals. This can be calculated by taking the maximum of the lower bounds (n1 and n2) and the minimum of the upper bounds (m1 and m2).
    #[must_use]
    pub fn intersection(&self, other: &Interval) -> Interval {
        let n = self.n.max(&other.n);
        let m = self.m.min(&other.m);
        Interval { n, m }
    }

    /// Returns the union of two intervals. The union of two intervals [n1, m1] and [n2, m2] is defined as the smallest interval that contains both intervals. This can be calculated by taking the minimum of the lower bounds (n1 and n2) and the maximum of the upper bounds (m1 and m2).
    #[must_use]
    pub fn addition(&self, other: &Interval) -> Interval {
        let n = self.n.plus(&other.n);
        let m = self.m.plus(&other.m);
        // trace!("### Adding intervals: {} + {} = [{}, {}]", self, other, n, m);
        Interval { n, m }
    }
}

impl Display for Interval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}, {}]", self.n, self.m)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bag, Cardinality, Max, Min, Rbe};
    use proptest::collection::vec;
    use proptest::prelude::*;
    use std::collections::HashMap;

    /// How often each symbol occurs.
    type Counts = [usize; 3];

    /// Gives each symbol a number of its own, as in ShEx, and leaves out those for which there is none.
    fn number(expr: Rbe<usize>, next: &mut usize) -> Rbe<usize> {
        let mut each = |values: Vec<_>| values.into_iter().map(|it| number(it, next)).collect();
        match expr {
            Rbe::And { values } => Rbe::And { values: each(values) },
            Rbe::Or { values } => Rbe::Or { values: each(values) },
            Rbe::Repeat { value, card } => Rbe::Repeat {
                value: Box::new(number(*value, next)),
                card,
            },
            Rbe::Star { value } => Rbe::Star {
                value: Box::new(number(*value, next)),
            },
            Rbe::Plus { value } => Rbe::Plus {
                value: Box::new(number(*value, next)),
            },
            Rbe::Symbol { card, .. } if *next < 3 => {
                *next += 1;
                Rbe::Symbol { value: *next - 1, card }
            },
            _ => Rbe::Empty,
        }
    }

    fn expression() -> impl Strategy<Value = Rbe<usize>> {
        let card = || {
            (0..4usize, prop_oneof![(0..3usize).prop_map(Some), Just(None)]).prop_map(|(min, more)| {
                let max = more.map_or(Max::Unbounded, |more| Max::IntMax(min + more));
                Cardinality::from(Min::from(min), max)
            })
        };
        let leaf = prop_oneof![
            1 => Just(Rbe::Empty),
            9 => card().prop_map(|card| Rbe::Symbol { value: 0, card }),
        ];
        let expr = leaf.prop_recursive(4, 12, 3, move |inner| {
            let one = inner.clone().prop_map(Box::new);
            prop_oneof![
                2 => vec(inner.clone(), 1..4).prop_map(|values| Rbe::And { values }),
                2 => vec(inner, 1..4).prop_map(|values| Rbe::Or { values }),
                1 => one.clone().prop_map(|value| Rbe::Star { value }),
                1 => one.clone().prop_map(|value| Rbe::Plus { value }),
                3 => (one, card()).prop_map(|(value, card)| Rbe::Repeat { value, card }),
            ]
        });
        expr.prop_map(|expr| number(expr, &mut 0))
    }

    /// Tries every way to divide the symbols among the matches of an expression.
    #[derive(Default)]
    struct Divisions {
        known: HashMap<(*const Rbe<usize>, Counts, usize), bool>,
    }

    impl Divisions {
        fn some(&mut self, counts: Counts, mut test: impl FnMut(&mut Self, Counts, Counts) -> bool) -> bool {
            let [a, b, c] = counts;
            let parts = (0..=a).flat_map(|a| (0..=b).flat_map(move |b| (0..=c).map(move |c| [a, b, c])));
            parts.into_iter().any(|part| {
                let rest = std::array::from_fn(|at| counts[at] - part[at]);
                test(self, part, rest)
            })
        }

        /// Whether `counts` are `times` matches of `expr` together.
        fn matches(&mut self, expr: &Rbe<usize>, counts: Counts, times: usize) -> bool {
            let key = (std::ptr::from_ref(expr), counts, times);
            if let Some(known) = self.known.get(&key) {
                return *known;
            }
            let answer = match times {
                0 => counts == [0; 3],
                1 => self.once(expr, counts),
                _ => self.some(counts, |this, part, rest| {
                    this.matches(expr, part, 1) && this.matches(expr, rest, times - 1)
                }),
            };
            self.known.insert(key, answer);
            answer
        }

        fn once(&mut self, expr: &Rbe<usize>, counts: Counts) -> bool {
            let all: usize = counts.iter().sum();
            // More repetitions than symbols are only there for the lower bound
            let mut times = |value, min: usize, max: usize| {
                (min..=max.min(min.max(all))).any(|times| self.matches(value, counts, times))
            };
            match expr {
                Rbe::Fail { .. } => false,
                Rbe::Empty => all == 0,
                Rbe::Symbol { value, card } => counts[*value] == all && card.contains(all),
                Rbe::Star { value } => times(value, 0, all),
                Rbe::Plus { value } => times(value, 1, all.max(1)),
                Rbe::Repeat { value, card } => match card.max {
                    Max::Unbounded => times(value, card.min.value, usize::MAX),
                    Max::IntMax(max) => times(value, card.min.value, max),
                },
                Rbe::Or { values } => values.iter().any(|it| self.matches(it, counts, 1)),
                Rbe::And { values } => self.each(values, counts),
            }
        }

        fn each(&mut self, values: &[Rbe<usize>], counts: Counts) -> bool {
            match values {
                [] => counts == [0; 3],
                [first, others @ ..] => self.some(counts, |this, part, rest| {
                    this.matches(first, part, 1) && this.each(others, rest)
                }),
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1_000))]

        #[test]
        fn it_holds_the_numbers_of_matches(expr in expression(), a in 0..7usize, b in 0..4usize, c in 0..3usize) {
            let mut counts = [a, b, c];
            let symbols = expr.symbols();
            (0..3).filter(|it| !symbols.contains(it)).for_each(|it| counts[it] = 0);
            let mut bag = Bag::new();
            counts.iter().enumerate().for_each(|(symbol, count)| {
                bag.insert_many(symbol, *count);
            });
            let interval = expr.interval(&bag);
            let mut divisions = Divisions::default();
            for times in 0..6 {
                let expected = divisions.matches(&expr, counts, times);
                prop_assert_eq!(interval.contains(times), expected, "{} times {} in {:?}", times, expr, counts);
            }
        }
    }
}
