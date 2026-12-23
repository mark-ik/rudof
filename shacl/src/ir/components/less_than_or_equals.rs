use rudof_rdf::rdf_core::SHACLPath;
use std::fmt::{Display, Formatter};

/// sh:lessThanOrEquals specifies the condition that each value node is smaller
/// than or equal to all the nodes that can be reached from the focus node via
/// the SHACL property path that is the value of sh:lessThanOrEquals.
///
/// https://www.w3.org/TR/shacl12-core/#LessThanOrEqualsConstraintComponent
#[derive(Debug, Clone)]
pub struct LessThanOrEquals {
    path: SHACLPath,
}

impl LessThanOrEquals {
    pub fn new(path: SHACLPath) -> Self {
        LessThanOrEquals { path }
    }

    pub fn path(&self) -> &SHACLPath {
        &self.path
    }
}

impl Display for LessThanOrEquals {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "LessThanOrEquals: {}", self.path())
    }
}
