use rudof_iri::IriS;
use std::fmt::{Display, Formatter};

/// sh:uniqueValuesFor specifies the condition that no other target node of the
/// shape has the same values as a value node for all the given properties.
///
/// https://www.w3.org/TR/shacl12-core/#UniqueValuesForConstraintComponent
#[derive(Debug, Clone)]
pub struct UniqueValuesFor {
    properties: Vec<IriS>,
}

impl UniqueValuesFor {
    pub fn new(properties: Vec<IriS>) -> Self {
        UniqueValuesFor { properties }
    }

    pub fn properties(&self) -> &[IriS] {
        &self.properties
    }
}

impl Display for UniqueValuesFor {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let properties: Vec<_> = self.properties().iter().map(ToString::to_string).collect();
        write!(f, "UniqueValuesFor: {}", properties.join(", "))
    }
}
