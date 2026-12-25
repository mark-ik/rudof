//! Finds one match, for a caller that knows already which references hold.
//!
//! There are k^n ways to give n values to k components, and [`RbeTable::matches`] goes through them one by one.
//! With the references known, two values that the same components accept are alike, and only how many of them
//! each component gets matters. This search goes through these numbers, without those that
//! [`RbeStruct::feasible`] refutes.

use crate::match_cond::MatchKind;
use crate::rbe_struct::RbeStruct;
use crate::{Bag, Component, Context, Key, Pending, RbeTable, Ref, Value};
use core::hash::Hash;
use indexmap::IndexMap;
use serde::Serialize;
use std::collections::HashMap;
use std::fmt::Debug;

impl<K, V, R, Ctx, P> RbeTable<K, V, R, Ctx, P>
where
    K: Key,
    V: Value,
    R: Ref,
    Ctx: Context,
    P: MatchKind<K, V, R, Ctx> + Clone + PartialEq + Eq + Hash + Debug + Serialize,
{
    /// Looks for a way to give each value to a component that accepts it, with numbers that fit the expression.
    /// A component accepts a value if its condition does, and if `holds` is true for the references of that
    /// condition. `accept` gets the component of each value and can refuse a match: the search then goes on with
    /// other numbers. It gives up as soon as `stop` is true.
    pub fn find_match(
        &self,
        values: &[(K, V, Ctx)],
        holds: impl Fn(&V, &R) -> bool,
        mut accept: impl FnMut(&[Component]) -> bool,
        stop: impl Fn() -> bool,
    ) -> Option<Pending<K, V, R>> {
        let mut accepted = Vec::with_capacity(values.len());
        // The places of the values that the same components accept
        let mut classes: IndexMap<Vec<Component>, Vec<usize>> = IndexMap::new();
        for (place, (key, value, ctx)) in values.iter().enumerate() {
            if stop() {
                return None;
            }
            let mut by: IndexMap<Component, Pending<K, V, R>> = IndexMap::new();
            for component in self.key_components.get(key)? {
                if let Ok(mut pending) = self.component_cond[component].matches(value, ctx)
                    && pending.iter_vr().all(|(value, reference, _)| holds(value, reference))
                {
                    pending.annotate_key(key);
                    by.insert(*component, pending);
                }
            }
            if by.is_empty() {
                return None;
            }
            classes.entry(by.keys().copied().collect()).or_default().push(place);
            accepted.push(by);
        }
        // Those with the fewest choices first
        classes.sort_by(|a, _, b, _| a.len().cmp(&b.len()));

        let mut search = Search::new(
            &self.rbe,
            classes.iter().map(|(by, places)| (by.as_slice(), places.len())),
        );
        while !stop() {
            if search.is_complete() && self.rbe.accepts(&search.bag(), self.open) {
                let mut matched = vec![Component::new(); values.len()];
                let mut places = classes.values().flatten();
                for (component, count) in search.numbers() {
                    places
                        .by_ref()
                        .take(count)
                        .for_each(|place| matched[*place] = component);
                }
                if accept(&matched) {
                    let mut pending = Pending::empty();
                    for (mut by, component) in accepted.into_iter().zip(&matched) {
                        pending.merge(by.swap_remove(component)?);
                    }
                    return Some(pending);
                }
            }
            if !search.advance() {
                break;
            }
        }
        None
    }
}

/// Goes through how many values of each class each of its components gets, the largest numbers first.
struct Search<'a> {
    rbe: &'a RbeStruct<Component>,
    /// How many values each component has, and how many it can have at most.
    least: HashMap<Component, usize>,
    most: HashMap<Component, usize>,
    /// The components of each class, and how many of its values are left.
    classes: Vec<(&'a [Component], usize)>,
    /// Each component of each class, as places in `classes`.
    steps: Vec<(usize, usize)>,
    /// How many values each step has given, and the fewest that it can give.
    given: Vec<(usize, usize)>,
    refuted: bool,
}

impl<'a> Search<'a> {
    fn new(rbe: &'a RbeStruct<Component>, classes: impl Iterator<Item = (&'a [Component], usize)>) -> Self {
        let classes: Vec<_> = classes.collect();
        let mut most = HashMap::new();
        let mut steps = Vec::new();
        for (class, (components, count)) in classes.iter().enumerate() {
            for (at, component) in components.iter().enumerate() {
                *most.entry(*component).or_insert(0) += count;
                steps.push((class, at));
            }
        }
        let least = most.keys().map(|component| (*component, 0)).collect();
        Search {
            rbe,
            least,
            most,
            classes,
            steps,
            given: Vec::new(),
            refuted: false,
        }
    }

    fn is_complete(&self) -> bool {
        self.given.len() == self.steps.len()
    }

    fn numbers(&self) -> impl Iterator<Item = (Component, usize)> {
        let components = self.steps.iter().map(|(class, at)| self.classes[*class].0[*at]);
        components.zip(self.given.iter().map(|(count, _)| *count))
    }

    fn bag(&self) -> Bag<Component> {
        let mut bag = Bag::new();
        for (component, count) in self.numbers() {
            bag.insert_many(component, count);
        }
        bag
    }

    /// Goes on by one step, or goes back by one if there is nothing more to try there. `false` at the end.
    fn advance(&mut self) -> bool {
        let next = if self.refuted || self.is_complete() {
            let Some((count, fewest)) = self.take_back() else {
                return false;
            };
            (count > fewest).then(|| (count - 1, fewest))
        } else {
            let (most, fewest) = self.range();
            (most >= fewest).then_some((most, fewest))
        };
        match next {
            Some((count, fewest)) => self.give(count, fewest),
            None => self.refuted = true,
        }
        true
    }

    /// The next component gets `count` of the values that are left in its class.
    fn give(&mut self, count: usize, fewest: usize) {
        let (class, at) = self.steps[self.given.len()];
        let (components, left) = &mut self.classes[class];
        *self.least.entry(components[at]).or_default() += count;
        *self.most.entry(components[at]).or_default() -= *left - count;
        *left -= count;
        for later in &components[at + 1..] {
            *self.most.entry(*later).or_default() -= count;
        }
        self.given.push((count, fewest));
        self.refuted = !self.rbe.feasible(&self.least, &self.most);
    }

    fn take_back(&mut self) -> Option<(usize, usize)> {
        let (count, fewest) = self.given.pop()?;
        let (class, at) = self.steps[self.given.len()];
        let (components, left) = &mut self.classes[class];
        *left += count;
        *self.least.entry(components[at]).or_default() -= count;
        *self.most.entry(components[at]).or_default() += *left - count;
        for later in &components[at + 1..] {
            *self.most.entry(*later).or_default() += count;
        }
        Some((count, fewest))
    }

    /// The most and the fewest values that the next component can get. The rest of its class has to be enough for the
    /// components after it, and no more than they can take.
    fn range(&mut self) -> (usize, usize) {
        let (class, at) = self.steps[self.given.len()];
        let (components, left) = self.classes[class];
        let (most, fewest) = self.bounds(components[at], left);
        let (mut enough, mut needed) = (0, 0);
        for later in &components[at + 1..] {
            let (most, fewest) = self.bounds(*later, left);
            enough += most;
            needed += fewest;
        }
        (
            most.min(left.saturating_sub(needed)),
            fewest.max(left.saturating_sub(enough)),
        )
    }

    /// The most and the fewest of these values that a component can get, if only its own numbers matter.
    fn bounds(&mut self, component: Component, values: usize) -> (usize, usize) {
        let most = first_of(values, |count| !self.allows(component, count + 1, 0));
        let fewest = first_of(values, |count| self.allows(component, 0, values - count));
        (most, fewest)
    }

    /// Whether a component can get at least `more` values, and `fewer` less than it could.
    fn allows(&mut self, component: Component, more: usize, fewer: usize) -> bool {
        let before = (self.least[&component], self.most[&component]);
        self.least.insert(component, before.0 + more);
        self.most.insert(component, before.1 - fewer);
        let allows = self.rbe.feasible(&self.least, &self.most);
        self.least.insert(component, before.0);
        self.most.insert(component, before.1);
        allows
    }
}

/// The first number for which a test holds that goes on to hold, `end` if there is none before.
fn first_of(end: usize, mut test: impl FnMut(usize) -> bool) -> usize {
    let (mut from, mut to) = (0, end);
    while from < to {
        let middle = from + (to - from) / 2;
        if test(middle) {
            to = middle;
        } else {
            from = middle + 1;
        }
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Max;
    use crate::rbe_table::tests::{Table, is_x, is_y, ref_};
    use proptest::collection::{hash_set, vec};
    use proptest::prelude::*;
    use proptest::sample::select;
    use std::cell::Cell;
    use std::collections::BTreeSet;

    type Part = (char, usize, (usize, usize), bool, usize);

    /// Each component is in the expression once, as in ShEx.
    fn table(parts: Vec<Part>) -> Table {
        let mut table = Table::new();
        let mut expression: Option<RbeStruct<Component>> = None;
        for (key, condition, (min, more), and, repeat) in parts {
            let conditions = [is_x(), is_y(), ref_("t", 't'), ref_("u", 'u')];
            let max = if more == 3 {
                Max::Unbounded
            } else {
                Max::IntMax(min + more)
            };
            let part = RbeStruct::symbol(table.add_component(key, &conditions[condition]), min, max);
            let whole = match expression {
                Some(before) if and => RbeStruct::and([before, part]),
                Some(before) => RbeStruct::or([before, part]),
                None => part,
            };
            expression = Some(match repeat {
                0 => RbeStruct::star(whole),
                1 => RbeStruct::plus(whole),
                2 => RbeStruct::opt(whole),
                3 => RbeStruct::repeat(whole, 1, Max::IntMax(2)),
                _ => whole,
            });
        }
        table.with_rbe(expression.unwrap());
        table
    }

    fn sorted(components: &[Component]) -> Vec<Component> {
        let mut components = components.to_vec();
        components.sort();
        components
    }

    fn add(count: &Cell<usize>) -> usize {
        count.set(count.get() + 1);
        count.get()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        #[test]
        fn has_the_numbers_that_trying_every_way_has(
            parts in vec((select(vec!['p', 'q']), 0..4usize, (0..3usize, 0..4usize), any::<bool>(), 0..10usize), 1..5),
            values in vec((select(vec!['p', 'q']), select(vec!['x', 'y', 'z']), Just(' ')), 0..6),
            references in hash_set((select(vec!['x', 'y', 'z']), select(vec!['t', 'u'])), 0..5),
        ) {
            let table = table(parts);
            let values: Vec<_> = values.into_iter().filter(|(key, _, _)| table.keys().any(|it| it == key)).collect();
            let holds = |value: &char, reference: &char| references.contains(&(*value, *reference));
            let mut ways = table.matches(values.clone()).unwrap();
            let mut expected = BTreeSet::new();
            while let Some(way) = ways.next() {
                if way.is_ok_and(|pending| pending.iter_vr().all(|(value, reference, _)| holds(value, reference))) {
                    expected.insert(sorted(ways.matched_components()));
                }
            }

            let (mut found, mut tried) = (BTreeSet::new(), BTreeSet::new());
            let refuse = |matched: &[Component]| {
                let mut way: Vec<_> = values.iter().zip(matched.iter().copied()).collect();
                way.sort();
                assert!(tried.insert(way), "the same numbers twice");
                found.insert(sorted(matched));
                false
            };
            prop_assert_eq!(table.find_match(&values, holds, refuse, || false), None);
            prop_assert_eq!(&found, &expected);

            let mut matched = Vec::new();
            let take = |it: &[Component]| {
                matched = it.to_vec();
                true
            };
            let pending = table.find_match(&values, holds, take, || false);
            prop_assert_eq!(pending.is_some(), !expected.is_empty());
            if let Some(pending) = pending {
                let mut wanted = Pending::empty();
                for ((key, value, ctx), component) in values.iter().zip(&matched) {
                    prop_assert_eq!(table.get_key(component), Some(key));
                    let mut more = table.get_condition(component).unwrap().matches(value, ctx).unwrap();
                    more.annotate_key(key);
                    wanted.merge(more);
                }
                prop_assert_eq!(pending, wanted);
            }
        }
    }

    /// There are 2^10000 ways to give these values to the components.
    #[test]
    fn many_values_take_no_time() {
        let values = vec![('p', 'x', ' '); 10_000];
        let numbers = |min, max, reference_holds| {
            let mut table = Table::new();
            let first = table.add_component('p', &is_x());
            let second = table.add_component('p', &ref_("t", 't'));
            table.with_rbe(RbeStruct::and([
                RbeStruct::symbol(first, 0, Max::IntMax(3_000)),
                RbeStruct::symbol(second, min, max),
            ]));
            let mut has_first = 0;
            let count = |matched: &[Component]| {
                has_first = matched.iter().filter(|it| **it == first).count();
                true
            };
            let holds = |_: &char, _: &char| reference_holds;
            let steps = Cell::new(0);
            let found = table.find_match(&values, holds, count, || add(&steps) == 0);
            assert!(steps.get() < values.len() + 10, "{}", steps.get());
            found.map(|_| has_first)
        };
        assert_eq!(numbers(7_001, Max::Unbounded, true), Some(2_999));
        assert_eq!(numbers(0, Max::IntMax(6_999), true), None);
        assert_eq!(numbers(0, Max::Unbounded, false), None);
    }

    /// Looks for a match of so many equal values, and says how many steps it takes when each value is looked at.
    fn steps(values: usize, expression: impl FnOnce(&mut Table) -> RbeStruct<Component>) -> (bool, usize) {
        let mut table = Table::new();
        let expression = expression(&mut table);
        table.with_rbe(expression);
        let steps = Cell::new(0);
        let equal = vec![('p', 'x', ' '); values];
        let found = table.find_match(&equal, |_, _| true, |_| true, || add(&steps) == 0);
        (found.is_some(), steps.get() - values)
    }

    fn symbol(table: &mut Table, min: usize, max: Max) -> RbeStruct<Component> {
        RbeStruct::symbol(table.add_component('p', &is_x()), min, max)
    }

    proptest! {
        #[test]
        fn a_group_needs_no_way_back(
            parts in vec((0..50usize, prop_oneof![(0..50usize).prop_map(Some), Just(None)]), 1..7),
            values in 0..400usize,
        ) {
            let least: usize = parts.iter().map(|(min, _)| min).sum();
            let most = parts.iter().map(|(min, more)| Some(min + (*more)?)).sum::<Option<usize>>();
            let (found, steps) = steps(values, |table| {
                let max = |min, more: Option<usize>| more.map_or(Max::Unbounded, |more| Max::IntMax(min + more));
                RbeStruct::and(parts.iter().map(|(min, more)| symbol(table, *min, max(*min, *more))))
            });
            prop_assert_eq!(found, least <= values && most.is_none_or(|most| values <= most));
            prop_assert!(steps <= parts.len() + 1, "{}", steps);
        }
    }

    #[test]
    fn the_way_back_is_short() {
        let of_groups = |values| {
            steps(values, |table| {
                let mut group = || RbeStruct::and([(); 2].map(|()| symbol(table, 0, Max::IntMax(100))));
                RbeStruct::or([group(), group(), group()])
            })
        };
        assert_eq!(of_groups(200), (true, 7));
        assert_eq!(of_groups(201), (false, 808));

        let repeated = |values| {
            steps(values, |table| {
                let group = [4, 5].map(|count| symbol(table, count, Max::IntMax(count)));
                RbeStruct::star(RbeStruct::and(group))
            })
        };
        assert_eq!(repeated(900), (true, 1_493));
        assert_eq!(repeated(901), (false, 2_691));
    }

    /// The last 100 values have to go to the second component, and with them it has too many however many of the
    /// others the first one takes.
    #[test]
    fn values_without_a_choice_come_first() {
        let mut table = Table::new();
        let first = table.add_component('p', &is_x());
        let second = table.add_component('p', &ref_("t", 't'));
        table.with_rbe(RbeStruct::and([
            RbeStruct::symbol(first, 0, Max::IntMax(3_000)),
            RbeStruct::symbol(second, 0, Max::IntMax(7_050)),
        ]));
        let values = [vec![('p', 'x', ' '); 10_000], vec![('p', 'z', ' '); 100]].concat();
        let steps = Cell::new(0);
        assert_eq!(
            table.find_match(&values, |_, _| true, |_| true, || add(&steps) == 0),
            None
        );
        assert!(steps.get() < values.len() + 10, "{}", steps.get());
    }

    #[test]
    fn it_can_be_stopped() {
        let mut table = Table::new();
        let components = [
            table.add_component('p', &is_x()),
            table.add_component('p', &ref_("t", 't')),
        ];
        table.with_rbe(RbeStruct::and(
            components.map(|it| RbeStruct::symbol(it, 0, Max::Unbounded)),
        ));
        let values = [('p', 'x', ' '); 100];
        // How often it asks for a reference and finds a match, if it is stopped after so many steps
        let work = |last: usize| {
            let [steps, asked, found] = [0; 3].map(Cell::new);
            let holds = |_: &char, _: &char| add(&asked) > 0;
            let refuse = |_: &[Component]| add(&found) == 0;
            assert_eq!(table.find_match(&values, holds, refuse, || add(&steps) > last), None);
            (asked.get(), found.get())
        };
        assert_eq!(work(0), (0, 0));
        assert_eq!(work(50), (50, 0));
        assert_eq!(work(103), (100, 1));
        assert_eq!(work(usize::MAX), (100, 101));
    }

    #[test]
    fn a_component_outside_of_the_expression_takes_no_value() {
        let mut table = Table::new();
        let inside = table.add_component('p', &is_x());
        table.add_component('q', &is_y());
        table.with_rbe(RbeStruct::symbol(inside, 0, Max::Unbounded));
        let matches = |values: &[_]| table.find_match(values, |_, _| true, |_| true, || false).is_some();
        assert!(matches(&[('p', 'x', ' ')]));
        assert!(!matches(&[('p', 'x', ' '), ('q', 'y', ' ')]));
    }
}
