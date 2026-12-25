//! Finds one match, for a caller that knows already which references hold.

use crate::division::Class;
use crate::match_cond::MatchKind;
use crate::{Component, Context, Division, Key, Pending, RbeTable, Ref, Value};
use core::hash::Hash;
use serde::Serialize;
use std::fmt::Debug;

impl<K, V, R, Ctx, P> RbeTable<K, V, R, Ctx, P>
where
    K: Key,
    V: Value,
    R: Ref,
    Ctx: Context,
    P: MatchKind<K, V, R, Ctx> + Clone + PartialEq + Eq + Hash + Debug + Serialize,
{
    /// Looks for a way to give each value to a component that accepts it: see [`Division::find`].
    pub fn find_match(
        &self,
        values: &[(K, V, Ctx)],
        holds: impl Fn(&V, &R) -> bool,
        mut accept: impl FnMut(&[Component]) -> bool,
        stop: impl Fn() -> bool,
    ) -> Option<Pending<K, V, R>> {
        let division = Division {
            tables: vec![self],
            limits: Vec::new(),
            others: Vec::new(),
        };
        let mut matched = Vec::new();
        let accept = |places: &[(usize, Component)]| {
            matched = places.iter().map(|(_, component)| *component).collect();
            accept(&matched)
        };
        let found = division.find(values, holds, accept, stop);
        found.then(|| self.pending(values.iter().zip(matched)))?
    }

    /// Whether [`Self::find_match`] finds a match, for a caller that knows how many values are accepted by which
    /// components, and by no others.
    pub fn fits(&self, kinds: impl IntoIterator<Item = (Vec<Component>, usize)>, stop: impl Fn() -> bool) -> bool {
        let class = |(components, count): (Vec<Component>, usize)| {
            let places: Vec<_> = components.into_iter().map(|it| (0, it)).collect();
            (!places.is_empty()).then(|| Class::of(places, count))
        };
        let kinds = kinds.into_iter().filter(|(_, count)| *count > 0);
        let Some(classes) = kinds.map(class).collect() else {
            return false;
        };
        let division = Division {
            tables: vec![self],
            limits: Vec::new(),
            others: Vec::new(),
        };
        division.search(classes, |_| true, stop)
    }

    /// The references of the conditions with which these components accept these values.
    pub fn pending<'a>(
        &self,
        matched: impl IntoIterator<Item = (&'a (K, V, Ctx), Component)>,
    ) -> Option<Pending<K, V, R>>
    where
        K: 'a,
        V: 'a,
        Ctx: 'a,
    {
        let mut pending = Pending::empty();
        for ((key, value, ctx), component) in matched {
            let mut more = self.component_cond.get(&component)?.matches(value, ctx).ok()?;
            more.annotate_key(key);
            pending.merge(more);
        }
        Some(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rbe_table::tests::{Table, is_x, is_y, ref_};
    use crate::{Max, RbeStruct};
    use proptest::collection::{hash_set, vec};
    use proptest::prelude::*;
    use proptest::sample::select;
    use std::cell::Cell;
    use std::collections::{BTreeSet, HashMap};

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

            let mut kinds: HashMap<Vec<Component>, usize> = HashMap::new();
            for (key, value, ctx) in &values {
                let mut accepting = Vec::new();
                for (component, _, condition) in table.components().filter(|(_, it, _)| *it == key) {
                    let pending = condition.matches(value, ctx);
                    if pending.is_ok_and(|it| it.iter_vr().all(|(value, reference, _)| holds(value, reference))) {
                        accepting.push(component);
                    }
                }
                *kinds.entry(accepting).or_default() += 1;
            }
            prop_assert_eq!(table.fits(kinds, || false), !expected.is_empty());
        }
    }

    #[test]
    fn numbers_are_enough_to_say_whether_there_is_a_match() {
        let mut table = Table::new();
        let [first, second] = [(); 2].map(|()| table.add_component('p', &is_x()));
        table.with_rbe(RbeStruct::and([
            RbeStruct::symbol(first, 0, Max::IntMax(3_000)),
            RbeStruct::symbol(second, 5, Max::IntMax(7_000)),
        ]));
        let both = || vec![first, second];
        let fits = |kinds: &[(Vec<Component>, usize)]| table.fits(kinds.to_vec(), || false);
        assert!(fits(&[(both(), 10_000)]));
        assert!(!fits(&[(both(), 10_001)]));
        assert!(fits(&[(both(), 9_000), (vec![second], 1_000)]));
        assert!(!fits(&[(both(), 5), (vec![second], 7_001)]));
        assert!(!fits(&[(vec![first], 5)]));
        assert!(!fits(&[(both(), 5), (vec![], 1)]));
        assert!(fits(&[(both(), 5), (vec![], 0)]));
        assert!(!fits(&[]));
        assert!(!table.fits([(both(), 10_000)], || true));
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
