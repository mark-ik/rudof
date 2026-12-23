use crate::ir::components::joined;
use rudof_iri::IriS;
use std::fmt::{Display, Formatter};

/// The condition specified by sh:class is that each value node is a SHACL
/// instance of one of the given classes.
///
/// https://www.w3.org/TR/shacl12-core/#ClassConstraintComponent
#[derive(Debug, Clone)]
pub struct Class {
    classes: Vec<IriS>,
}

impl Class {
    pub fn new(classes: Vec<IriS>) -> Self {
        Class { classes }
    }

    pub fn classes(&self) -> &[IriS] {
        &self.classes
    }
}

impl Display for Class {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Class: {}", joined(self.classes()))
    }
}
