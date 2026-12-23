use crate::types::{MessageMap, Severity};
use std::collections::BTreeMap;

/// What a constraint declares for itself, where its shape declares it for all of its constraints.
/// The reifiers of its parameter triples hold it, or the value of `sh:sparql`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overrides<E> {
    pub severity: Option<Severity>,
    pub message: Option<MessageMap>,
    /// The constraint is deactivated if one of these is true.
    pub deactivated: Vec<E>,
}

impl<E> Default for Overrides<E> {
    fn default() -> Self {
        Self {
            severity: None,
            message: None,
            deactivated: Vec::new(),
        }
    }
}

/// A constraint of a shape: one of its components or one of its values of `sh:property`, by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConstraintIdx {
    Component(usize),
    Property(usize),
}

/// The [`Overrides`] of the constraints of a shape. Few constraints have any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeOverrides<E>(BTreeMap<ConstraintIdx, Overrides<E>>);

impl<E> Default for ShapeOverrides<E> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<E> ShapeOverrides<E> {
    pub fn get(&self, constraint: ConstraintIdx) -> Option<&Overrides<E>> {
        self.0.get(&constraint)
    }

    pub(crate) fn insert(&mut self, constraint: ConstraintIdx, overrides: Option<Overrides<E>>) {
        self.0.extend(overrides.map(|overrides| (constraint, overrides)));
    }

    pub(crate) fn expressions(&self) -> impl Iterator<Item = &E> {
        self.0.values().flat_map(|overrides| &overrides.deactivated)
    }

    /// The same overrides with each expression replaced by what `compile` makes of it.
    pub(crate) fn try_map<F, Error>(
        &self,
        mut compile: impl FnMut(&E) -> Result<F, Error>,
    ) -> Result<ShapeOverrides<F>, Error> {
        let compiled = self.0.iter().map(|(constraint, overrides)| {
            let overrides = Overrides {
                severity: overrides.severity.clone(),
                message: overrides.message.clone(),
                deactivated: overrides
                    .deactivated
                    .iter()
                    .map(&mut compile)
                    .collect::<Result<_, _>>()?,
            };
            Ok((*constraint, overrides))
        });
        Ok(ShapeOverrides(compiled.collect::<Result<_, _>>()?))
    }
}
