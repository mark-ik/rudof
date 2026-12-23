use crate::types::ClosedValue;
use rudof_iri::IriS;
use std::fmt::{Display, Formatter};

/// Closed Constraint Component.
///
/// The RDF data model offers a huge amount of flexibility. Any node can in
/// principle have values for any property. However, in some cases it makes
/// sense to specify conditions on which properties can be applied to nodes.
/// The SHACL Core language includes a property called sh:closed that can be
/// used to specify the condition that each value node has values only for
/// those properties that have been explicitly enumerated via the property
/// shapes specified for the shape via sh:property.
///
/// In SHACL 1.2, `sh:closed sh:ByTypes` takes the properties from the types of
/// each value node instead.
///
/// https://www.w3.org/TR/shacl12-core/#ClosedConstraintComponent
#[derive(Debug, Clone)]
pub struct Closed {
    closed: ClosedValue,
    ignored_properties: Vec<IriS>,
}

impl Closed {
    pub fn new(closed: ClosedValue, ignored_properties: Vec<IriS>) -> Self {
        Closed {
            closed,
            ignored_properties,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.is_closed()
    }

    pub fn closed(&self) -> ClosedValue {
        self.closed
    }

    pub fn ignored_properties(&self) -> &Vec<IriS> {
        &self.ignored_properties
    }
}

impl Display for Closed {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Closed: {}, ignored_properties: [{}]",
            self.closed,
            self.ignored_properties()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}
