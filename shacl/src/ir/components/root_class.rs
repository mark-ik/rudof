use crate::ir::components::joined;
use rudof_iri::IriS;
use std::fmt::{Display, Formatter};

/// sh:rootClass specifies the condition that each value node is one of the
/// given classes or a subclass of one, at any depth.
///
/// https://www.w3.org/TR/shacl12-core/#RootClassConstraintComponent
#[derive(Debug, Clone)]
pub struct RootClass {
    classes: Vec<IriS>,
}

impl RootClass {
    pub fn new(classes: Vec<IriS>) -> Self {
        RootClass { classes }
    }

    pub fn classes(&self) -> &[IriS] {
        &self.classes
    }
}

impl Display for RootClass {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "RootClass: {}", joined(self.classes()))
    }
}
