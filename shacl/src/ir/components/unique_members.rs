use std::fmt::{Display, Formatter};

/// sh:uniqueMembers specifies the condition that each value node is a SHACL
/// list and, if it is true, that no member is in the list twice.
///
/// https://www.w3.org/TR/shacl12-core/#UniqueMembersConstraintComponent
#[derive(Debug, Clone)]
pub struct UniqueMembers {
    unique_members: bool,
}

impl UniqueMembers {
    pub fn new(unique_members: bool) -> Self {
        UniqueMembers { unique_members }
    }

    pub fn unique_members(&self) -> bool {
        self.unique_members
    }
}

impl Display for UniqueMembers {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "UniqueMembers: {}", self.unique_members())
    }
}
