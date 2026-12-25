//! Divides values between expressions that all have to match.
//!
//! There are k^n ways to give n values to k components, and [`RbeTable::matches`] goes through them one by one.
//! With the references known, two values that the same components accept are alike, and only how many of them
//! each component gets matters. This search goes through these numbers, without those that
//! [`RbeStruct::feasible`](crate::RbeStruct::feasible) refutes.

use crate::match_cond::MatchKind;
use crate::partial_bag::PartialBag;
use crate::{Bag, Component, Context, Key, MatchCond, RbeTable, Ref, Value};
use core::hash::Hash;
use indexmap::IndexMap;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::mem::replace;

/// The place of an expression in a [`Division`], and one of its components.
pub type Place = (usize, Component);

/// Each value goes to a component of one of the `tables`, and each of these has to match what it gets.
pub struct Division<'a, K, V, R, Ctx, P = ()>
where
    K: Key,
    V: Value,
    R: Ref,
    Ctx: Context,
    P: MatchKind<K, V, R, Ctx> + Clone + PartialEq + Eq + Hash + Debug + Serialize,
{
    pub tables: Vec<&'a RbeTable<K, V, R, Ctx, P>>,
    pub limits: Vec<Limit<'a, K, V, R, Ctx, P>>,
    /// Values are only alike if the same components of these accept them too.
    pub others: Vec<&'a RbeTable<K, V, R, Ctx, P>>,
}

/// An expression that also has to match all that some of the tables get. The search passes over divisions in which
/// it can't, but not over all of them.
pub struct Limit<'a, K, V, R, Ctx, P = ()>
where
    K: Key,
    V: Value,
    R: Ref,
    Ctx: Context,
    P: MatchKind<K, V, R, Ctx> + Clone + PartialEq + Eq + Hash + Debug + Serialize,
{
    pub table: &'a RbeTable<K, V, R, Ctx, P>,
    /// The places of these tables.
    pub scope: HashSet<usize>,
    /// Whether values with this key can be there that no component of the limit accepts.
    pub ignores: Box<dyn Fn(&K) -> bool + 'a>,
}

impl<K, V, R, Ctx, P> Division<'_, K, V, R, Ctx, P>
where
    K: Key,
    V: Value,
    R: Ref,
    Ctx: Context,
    P: MatchKind<K, V, R, Ctx> + Clone + PartialEq + Eq + Hash + Debug + Serialize,
{
    /// Looks for a way to give each value to a component that accepts it, with numbers that fit the expressions.
    /// A component accepts a value if its condition does, and if `holds` is true for the references of that
    /// condition. `accept` gets the component of each value and can refuse a match: the search then goes on with
    /// other numbers. It gives up as soon as `stop` is true.
    pub fn find(
        &self,
        values: &[(K, V, Ctx)],
        holds: impl Fn(&V, &R) -> bool,
        mut accept: impl FnMut(&[Place]) -> bool,
        stop: impl Fn() -> bool,
    ) -> bool {
        let Some(classes) = self.classes(values, holds, &stop) else {
            return false;
        };
        let accept = |search: &Search| {
            let mut matched = vec![Place::default(); values.len()];
            let mut values = search.classes.iter().flat_map(|it| &it.values);
            for (place, count) in search.numbers() {
                values.by_ref().take(count).for_each(|value| matched[*value] = place);
            }
            accept(&matched)
        };
        self.search(classes, accept, stop)
    }

    /// Goes through the numbers that fit until `accept` or `stop` is true, and says whether `accept` was.
    pub(crate) fn search(
        &self,
        mut classes: Vec<Class>,
        mut accept: impl FnMut(&Search) -> bool,
        stop: impl Fn() -> bool,
    ) -> bool {
        // Those with the fewest choices first
        classes.sort_by_key(|it| it.places.len());
        let limits = self.limits.iter().map(|it| it.table);
        let tables = self.tables.iter().copied().chain(limits);
        let expressions: Vec<_> = tables.map(|it| it.rbe.rbe()).collect();
        let mut search = Search::new(PartialBag::new(&expressions), classes);
        while !stop() {
            if search.is_complete() && self.fits(&search) && accept(&search) {
                return true;
            }
            if !search.advance() {
                break;
            }
        }
        false
    }

    /// The values that are alike. `None` if one has no choice.
    fn classes(
        &self,
        values: &[(K, V, Ctx)],
        holds: impl Fn(&V, &R) -> bool,
        stop: impl Fn() -> bool,
    ) -> Option<Vec<Class>> {
        let limits = self.limits.iter().map(|it| it.table);
        let expressions = self
            .tables
            .iter()
            .copied()
            .chain(limits)
            .chain(self.others.iter().copied());
        let mut conditions: HashMap<&K, Vec<(Place, &MatchCond<K, V, R, Ctx, P>)>> = HashMap::new();
        for (at, table) in expressions.enumerate() {
            for (key, components) in &table.key_components {
                let of_key = components.iter().map(|it| ((at, *it), &table.component_cond[it]));
                conditions.entry(key).or_default().extend(of_key);
            }
        }
        let mut alike: IndexMap<(&K, Vec<Place>), Vec<usize>> = IndexMap::new();
        for (at, (key, value, ctx)) in values.iter().enumerate() {
            if stop() {
                return None;
            }
            let accepts = |condition: &MatchCond<K, V, R, Ctx, P>| {
                let pending = condition.matches(value, ctx);
                pending.is_ok_and(|it| it.iter_vr().all(|(value, reference, _)| holds(value, reference)))
            };
            let accepting = conditions.get(key)?.iter().filter(|(_, condition)| accepts(condition));
            let by = accepting.map(|(place, _)| *place).collect();
            alike.entry((key, by)).or_default().push(at);
        }
        let classes = alike
            .into_iter()
            .map(|((key, by), values)| self.class(key, &by, values));
        classes.collect()
    }

    /// The class of the values with this key that these components accept.
    fn class(&self, key: &K, by: &[Place], values: Vec<usize>) -> Option<Class> {
        let mut refuse = Vec::new();
        let mut about = Vec::new();
        for (at, limit) in self.limits.iter().enumerate() {
            let components: Vec<_> = by
                .iter()
                .copied()
                .filter(|(it, _)| *it == self.tables.len() + at)
                .collect();
            if !components.is_empty() {
                about.push((limit, components));
            } else if !(limit.ignores)(key) {
                refuse.push(limit);
            }
        }
        let can_go =
            |(table, _): &Place| *table < self.tables.len() && !refuse.iter().any(|it| it.scope.contains(table));
        let places: Vec<_> = by.iter().copied().filter(can_go).collect();
        if places.is_empty() {
            return None;
        }
        let share = |(limit, components): (&Limit<'_, K, V, R, Ctx, P>, _)| {
            Share::new(components, places.iter().map(|(table, _)| limit.scope.contains(table)))
        };
        let shares = about.into_iter().map(share).collect();
        Some(Class {
            left: values.len(),
            values,
            places,
            shares,
        })
    }

    fn fits(&self, search: &Search) -> bool {
        let mut bags: Vec<Bag<Component>> = self.tables.iter().map(|_| Bag::new()).collect();
        for ((table, component), count) in search.numbers() {
            bags[table].insert_many(component, count);
        }
        let mut tables = self.tables.iter().zip(&bags);
        tables.all(|(table, bag)| table.rbe.accepts(bag, table.open))
    }
}

/// Values that are alike.
pub(crate) struct Class {
    values: Vec<usize>,
    /// The components that they can go to.
    places: Vec<Place>,
    /// How many of them have no component yet.
    left: usize,
    shares: Vec<Share>,
}

/// What a limit has of a class.
struct Share {
    /// The components of the limit that accept these values.
    components: Vec<Place>,
    /// For each place of the class: whether the limit has what goes there, whether it has what goes to any later
    /// place, and to some later place.
    has: Vec<(bool, bool, bool)>,
    /// How many values it has for certain, from the places before.
    given: usize,
    /// The fewest and the most values that it can have in the end.
    numbers: (usize, usize),
}

impl Class {
    /// So many values that these components accept, without a limit.
    pub(crate) fn of(places: Vec<Place>, left: usize) -> Self {
        Class {
            values: Vec::new(),
            places,
            left,
            shares: Vec::new(),
        }
    }

    /// Tells the limits that the component at `at` gets between `least` and `most` of the values that are left.
    fn tell(&mut self, numbers: &mut Numbers, at: usize, least: usize, most: usize) {
        for share in &mut self.shares {
            let now = share.range(at, self.left, least, most);
            let before = replace(&mut share.numbers, now);
            if now == before {
                continue;
            }
            let only = share.components.len() == 1;
            for component in &share.components {
                numbers.change(*component, |(least, most)| {
                    let least = if only { least - before.0 + now.0 } else { least };
                    (least, most - before.1 + now.1)
                });
            }
        }
    }
}

impl Share {
    fn new(components: Vec<Place>, has: impl DoubleEndedIterator<Item = bool>) -> Self {
        let (mut all, mut some) = (true, false);
        let from_last = has.rev().map(|here| {
            let later = (all, some);
            (all, some) = (all && here, some || here);
            (here, later.0, later.1)
        });
        let mut has: Vec<_> = from_last.collect();
        has.reverse();
        Share {
            components,
            has,
            given: 0,
            numbers: (0, 0),
        }
    }

    fn range(&self, at: usize, left: usize, least: usize, most: usize) -> (usize, usize) {
        let (fewest, more) = match self.has[at] {
            (true, all, some) => (if all { left } else { least }, if some { left } else { most }),
            (false, all, some) => (if all { left - most } else { 0 }, if some { left - least } else { 0 }),
        };
        (self.given + fewest, self.given + more)
    }
}

/// How many values each component has, and how many it can have at most.
struct Numbers {
    numbers: HashMap<Place, (usize, usize)>,
    bag: PartialBag<Component>,
}

impl Numbers {
    fn change(&mut self, place: Place, change: impl FnOnce((usize, usize)) -> (usize, usize)) {
        let numbers = self.numbers.entry(place).or_default();
        *numbers = change(*numbers);
        self.bag.set(&place, numbers.0, numbers.1);
    }
}

/// Goes through how many values of each class each of its components gets, the largest numbers first.
pub(crate) struct Search {
    numbers: Numbers,
    classes: Vec<Class>,
    /// Each place of each class.
    steps: Vec<(usize, usize)>,
    /// How many values each step has given, and the fewest that it can give.
    given: Vec<(usize, usize)>,
    refuted: bool,
}

impl Search {
    fn new(bag: PartialBag<Component>, mut classes: Vec<Class>) -> Self {
        let mut numbers = Numbers {
            numbers: HashMap::new(),
            bag,
        };
        let mut steps = Vec::new();
        for (number, class) in classes.iter_mut().enumerate() {
            for (at, place) in class.places.iter().enumerate() {
                numbers.change(*place, |(least, most)| (least, most + class.left));
                steps.push((number, at));
            }
            class.tell(&mut numbers, 0, 0, class.left);
        }
        Search {
            refuted: !numbers.bag.is_feasible(),
            numbers,
            classes,
            steps,
            given: Vec::new(),
        }
    }

    fn is_complete(&self) -> bool {
        self.given.len() == self.steps.len()
    }

    fn numbers(&self) -> impl Iterator<Item = (Place, usize)> {
        let places = self.steps.iter().map(|(class, at)| self.classes[*class].places[*at]);
        places.zip(self.given.iter().map(|(count, _)| *count))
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
        let class = &mut self.classes[class];
        class.tell(&mut self.numbers, at, count, count);
        class.left -= count;
        let rest = class.left;
        self.numbers
            .change(class.places[at], |(least, most)| (least + count, most - rest));
        for later in &class.places[at + 1..] {
            self.numbers.change(*later, |(least, most)| (least, most - count));
        }
        for share in class.shares.iter_mut().filter(|it| it.has[at].0) {
            share.given += count;
        }
        self.given.push((count, fewest));
        self.refuted = !self.numbers.bag.is_feasible();
    }

    fn take_back(&mut self) -> Option<(usize, usize)> {
        let (count, fewest) = self.given.pop()?;
        let (class, at) = self.steps[self.given.len()];
        let class = &mut self.classes[class];
        let rest = class.left;
        class.left += count;
        self.numbers
            .change(class.places[at], |(least, most)| (least - count, most + rest));
        for later in &class.places[at + 1..] {
            self.numbers.change(*later, |(least, most)| (least, most + count));
        }
        for share in class.shares.iter_mut().filter(|it| it.has[at].0) {
            share.given -= count;
        }
        class.tell(&mut self.numbers, at, 0, class.left);
        Some((count, fewest))
    }

    /// The most and the fewest values that the next component can get. The rest of its class has to be enough for the
    /// components after it, and no more than they can take.
    fn range(&mut self) -> (usize, usize) {
        let (class, at) = self.steps[self.given.len()];
        let left = self.classes[class].left;
        let (most, fewest) = self.bounds(class, at, true);
        let (mut enough, mut needed) = (0, 0);
        for later in at + 1..self.classes[class].places.len() {
            // Without the limits, which would take too long for each of many components
            let (most, fewest) = self.bounds(class, later, false);
            enough += most;
            needed += fewest;
        }
        (
            most.min(left.saturating_sub(needed)),
            fewest.max(left.saturating_sub(enough)),
        )
    }

    /// The most and the fewest of the values left in a class that a component can get, if only its own numbers matter.
    fn bounds(&mut self, class: usize, at: usize, limits: bool) -> (usize, usize) {
        let left = self.classes[class].left;
        let most = first_of(left, |count| !self.allows(class, at, (count + 1, left), limits));
        let fewest = first_of(left, |count| self.allows(class, at, (0, count), limits));
        (most, fewest)
    }

    /// Whether a component can get at least `fewest` and at most `more` of the values left in a class.
    fn allows(&mut self, class: usize, at: usize, (fewest, more): (usize, usize), limits: bool) -> bool {
        let class = &mut self.classes[class];
        let numbers = &mut self.numbers;
        let place = class.places[at];
        let (least, most) = numbers.numbers[&place];
        numbers.bag.set(&place, least + fewest, most - (class.left - more));
        if limits {
            class.tell(numbers, at, fewest, more);
        }
        let allows = numbers.bag.is_feasible();
        numbers.bag.set(&place, least, most);
        if limits {
            class.tell(numbers, at, 0, class.left);
        }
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
    use crate::rbe_table::tests::{Table, is_x, is_y, ref_};
    use crate::{Max, RbeStruct};
    use proptest::collection::{hash_set, vec};
    use proptest::prelude::*;
    use proptest::sample::select;
    use std::cell::Cell;
    use std::collections::BTreeSet;

    /// Its triple constraints with a key, a condition and numbers, and whether each is one more or another choice.
    fn table() -> impl Strategy<Value = Table> {
        let part = (select(vec!['p', 'q']), 0..4usize, 0..3usize, 0..4usize, any::<bool>());
        (vec(part, 0..4), 0..4usize).prop_map(|(parts, repeat)| {
            let mut table = Table::new();
            let conditions = [is_x(), is_y(), ref_("t", 't'), ref_("u", 'u')];
            let mut expression = RbeStruct::empty();
            for (key, condition, min, more, and) in parts {
                let max = if more == 3 {
                    Max::Unbounded
                } else {
                    Max::IntMax(min + more)
                };
                let part = RbeStruct::symbol(table.add_component(key, &conditions[condition]), min, max);
                expression = if and {
                    RbeStruct::and([expression, part])
                } else {
                    RbeStruct::or([expression, part])
                };
            }
            table.with_rbe(match repeat {
                0 => RbeStruct::star(expression),
                1 => RbeStruct::opt(expression),
                _ => expression,
            });
            table
        })
    }

    type Values = Vec<(char, char, char)>;

    fn values() -> impl Strategy<Value = Values> {
        vec((select(vec!['p', 'q']), select(vec!['x', 'y', 'z']), Just(' ')), 0..6)
    }

    /// Every way to give the values to places that accept them.
    fn ways(tables: &[&Table], values: &Values, holds: &dyn Fn(&char, &char) -> bool) -> Vec<Vec<Place>> {
        let mut ways = vec![Vec::new()];
        for (key, value, ctx) in values {
            let mut places = Vec::new();
            for (at, table) in tables.iter().enumerate() {
                for (component, _, condition) in table.components().filter(|(_, it, _)| *it == key) {
                    let pending = condition.matches(value, ctx);
                    if pending.is_ok_and(|it| it.iter_vr().all(|(value, reference, _)| holds(value, reference))) {
                        places.push((at, component));
                    }
                }
            }
            let longer = |way: &Vec<Place>| places.iter().map(|it| [&way[..], &[*it]].concat()).collect::<Vec<_>>();
            ways = ways.iter().flat_map(longer).collect();
        }
        ways.retain(|way| {
            tables.iter().enumerate().all(|(at, table)| {
                let mut bag = Bag::new();
                let of_table = way.iter().filter(|(it, _)| *it == at);
                of_table.for_each(|(_, component)| {
                    bag.insert(*component);
                });
                table.rbe.accepts(&bag, false)
            })
        });
        ways
    }

    /// How many values each place has.
    fn sorted(way: &[Place]) -> Vec<Place> {
        let mut way = way.to_vec();
        way.sort();
        way
    }

    /// Whether the limit has a match of what its tables get, by trying every way.
    fn has_match(
        limit: &Limit<'_, char, char, char, char, crate::rbe_table::tests::TestKind>,
        values: &Values,
        way: &[Place],
        holds: &dyn Fn(&char, &char) -> bool,
    ) -> bool {
        let inside = values
            .iter()
            .zip(way)
            .filter(|(_, (table, _))| limit.scope.contains(table));
        let accepted = |it: &(char, char, char)| !ways(&[&open(limit.table)], &vec![*it], holds).is_empty();
        let (some, none): (Values, Values) = inside.map(|(value, _)| *value).partition(accepted);
        none.iter().all(|(key, _, _)| (limit.ignores)(key)) && !ways(&[limit.table], &some, holds).is_empty()
    }

    /// The same constraints, for any numbers.
    fn open(table: &Table) -> Table {
        let mut open = table.clone();
        open.with_rbe(RbeStruct::and(
            table
                .components()
                .map(|(it, _, _)| RbeStruct::symbol(it, 0, Max::Unbounded)),
        ));
        open
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        #[test]
        fn has_the_numbers_that_trying_every_way_has(
            tables in vec(table(), 1..4),
            others in vec(table(), 0..2),
            values in values(),
            references in hash_set((select(vec!['x', 'y', 'z']), select(vec!['t', 'u'])), 0..5),
        ) {
            let tables: Vec<_> = tables.iter().collect();
            let holds = |value: &char, reference: &char| references.contains(&(*value, *reference));
            let expected: BTreeSet<_> = ways(&tables, &values, &holds).iter().map(|it| sorted(it)).collect();
            let mut found = BTreeSet::new();
            let refuse = |way: &[Place]| {
                found.insert(sorted(way));
                false
            };
            let division = Division { tables: tables.clone(), limits: Vec::new(), others: others.iter().collect() };
            prop_assert!(!division.find(&values, holds, refuse, || false));
            prop_assert_eq!(&found, &expected);
            prop_assert_eq!(division.find(&values, holds, |_| true, || false), !expected.is_empty());
        }

        #[test]
        fn limits_only_leave_out_what_does_not_match_them(
            tables in vec(table(), 1..4),
            limits in vec((table(), hash_set(0..3usize, 0..4), hash_set(select(vec!['p', 'q']), 0..3)), 1..3),
            values in values(),
            references in hash_set((select(vec!['x', 'y', 'z']), select(vec!['t', 'u'])), 0..5),
        ) {
            let holds = |value: &char, reference: &char| references.contains(&(*value, *reference));
            let divisions = |with_limits| {
                let limits: Vec<_> = limits.iter().map(|(table, scope, ignored)| Limit {
                    table,
                    scope: scope.clone(),
                    ignores: Box::new(|key: &char| ignored.contains(key)),
                }).collect();
                let mut found = BTreeSet::new();
                let mut matches = BTreeSet::new();
                let refuse = |way: &[Place]| {
                    let mut of_values: Vec<_> = values.iter().copied().zip(way.iter().copied()).collect();
                    of_values.sort();
                    if limits.iter().all(|it| has_match(it, &values, way, &holds)) {
                        matches.insert(of_values.clone());
                    }
                    assert!(found.insert(of_values), "the same numbers twice");
                    false
                };
                let limits_too = || limits.iter().map(|it| Limit { table: it.table, scope: it.scope.clone(), ignores: Box::new(|key| (it.ignores)(key)) });
                let division = Division {
                    tables: tables.iter().collect(),
                    limits: if with_limits { limits_too().collect() } else { Vec::new() },
                    others: if with_limits { Vec::new() } else { limits.iter().map(|it| it.table).collect() },
                };
                division.find(&values, holds, refuse, || false);
                (found, matches)
            };
            let (all, matching) = divisions(false);
            let (left, matching_of_these) = divisions(true);
            prop_assert!(left.is_subset(&all));
            prop_assert_eq!(matching, matching_of_these);
        }
    }

    /// Looks for a way to give so many equal values to tables, and says in how many steps.
    fn steps(tables: &[Table], limits: Vec<(&Table, Vec<usize>)>, values: usize) -> (bool, usize) {
        let limit = |(table, scope): (_, Vec<usize>)| Limit {
            table,
            scope: scope.into_iter().collect(),
            ignores: Box::new(|_| false),
        };
        let division = Division {
            tables: tables.iter().collect(),
            limits: limits.into_iter().map(limit).collect(),
            others: Vec::new(),
        };
        let steps = Cell::new(0);
        let stop = || {
            steps.set(steps.get() + 1);
            false
        };
        let found = division.find(&vec![('p', 'x', ' '); values], |_, _| true, |_| true, stop);
        (found, steps.get() - values)
    }

    fn one(min: usize, max: Max) -> Table {
        let mut table = Table::new();
        let component = table.add_component('p', &is_x());
        table.with_rbe(RbeStruct::symbol(component, min, max));
        table
    }

    #[test]
    fn numbers_of_several_tables_take_no_time() {
        let tables = [
            one(0, Max::Unbounded),
            one(3_000, Max::IntMax(3_000)),
            one(0, Max::IntMax(5)),
        ];
        assert_eq!(steps(&tables, vec![], 10_000), (true, 4));
        assert_eq!(steps(&tables, vec![], 2_999), (false, 1));
    }

    #[test]
    fn a_limit_is_met_at_once() {
        let tables = [one(0, Max::Unbounded), one(0, Max::Unbounded), one(0, Max::Unbounded)];
        let limit = one(4_000, Max::IntMax(4_000));
        for scope in [vec![0], vec![1], vec![2], vec![0, 1], vec![1, 2], vec![0, 2]] {
            let (found, steps) = steps(&tables, vec![(&limit, scope.clone())], 10_000);
            assert!(found && steps < 10, "{scope:?} {steps}");
        }
        assert_eq!(steps(&tables, vec![(&limit, vec![0, 1, 2])], 10_000), (false, 1));
    }
}
