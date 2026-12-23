use rudof_iri::IriS;
use rudof_rdf::rdf_core::vocabs::RdfVocab;
use std::collections::HashSet;
use std::fmt::{Display, Formatter};

/// The values of `sh:closed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedValue {
    False,
    True,
    /// `sh:ByTypes`: closed to the properties that the shapes graph declares for the types of each value node.
    ByTypes,
}

impl ClosedValue {
    pub fn is_closed(self) -> bool {
        self != ClosedValue::False
    }
}

impl Display for ClosedValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ClosedValue::False => "false",
            ClosedValue::True => "true",
            ClosedValue::ByTypes => "sh:ByTypes",
        })
    }
}

#[derive(Debug, Clone, Default)]
pub enum ClosedInfo {
    Yes {
        /// Properties that have been declared as ignored
        ignored_properties: HashSet<IriS>,
        /// Properties that appear in the definition
        defined_properties: HashSet<IriS>,
    },
    /// The types of a value node decide which other properties it can have
    ByTypes { ignored_properties: HashSet<IriS> },

    #[default]
    No,
}

impl ClosedInfo {
    pub fn is_closed(&self) -> bool {
        !matches!(self, ClosedInfo::No)
    }

    pub fn ignored_properties(&self) -> Option<&HashSet<IriS>> {
        match self {
            ClosedInfo::Yes { ignored_properties, .. } | ClosedInfo::ByTypes { ignored_properties } => {
                Some(ignored_properties)
            },
            ClosedInfo::No => None,
        }
    }

    pub fn defined_properties(&self) -> Option<&HashSet<IriS>> {
        match self {
            ClosedInfo::Yes { defined_properties, .. } => Some(defined_properties),
            ClosedInfo::ByTypes { .. } | ClosedInfo::No => None,
        }
    }

    /// Allowed properties are the union of ignored properties and the properties that are defined in a shape.
    /// If the types of a value node decide, these are only the ones that every value node can have.
    pub fn allowed_properties(&self) -> Option<HashSet<IriS>> {
        match self {
            ClosedInfo::Yes {
                defined_properties,
                ignored_properties,
            } => {
                let result = defined_properties.union(ignored_properties).cloned().collect();
                Some(result)
            },
            ClosedInfo::ByTypes { ignored_properties } => {
                let mut result = ignored_properties.clone();
                result.insert(RdfVocab::rdf_type().clone());
                Some(result)
            },
            ClosedInfo::No => None,
        }
    }
}
