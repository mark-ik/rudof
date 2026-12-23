use rudof_rdf::rdf_core::SHACLPath;
use std::fmt::{Display, Formatter};

/// sh:lessThan specifies the condition that each value node is smaller than all
/// the nodes that can be reached from the focus node via the SHACL property
/// path that is the value of sh:lessThan.
///
/// https://www.w3.org/TR/shacl12-core/#LessThanConstraintComponent
#[derive(Debug, Clone)]
pub struct LessThan {
    path: SHACLPath,
}

impl LessThan {
    pub fn new(path: SHACLPath) -> Self {
        LessThan { path }
    }

    pub fn path(&self) -> &SHACLPath {
        &self.path
    }
}

impl Display for LessThan {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "LessThan: {}", self.path())
    }
}
