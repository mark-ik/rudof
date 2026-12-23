use crate::ir::components::joined;
use rudof_iri::IriS;
use std::fmt::{Display, Formatter};

/// sh:datatype specifies a condition to be satisfied with regards to the
/// datatype of each value node, which is one of the given ones.
///
/// https://www.w3.org/TR/shacl12-core/#DatatypeConstraintComponent
#[derive(Debug, Clone)]
pub struct Datatype {
    datatypes: Vec<IriS>,
}

impl Datatype {
    pub fn new(datatypes: Vec<IriS>) -> Self {
        Datatype { datatypes }
    }

    pub fn datatypes(&self) -> &[IriS] {
        &self.datatypes
    }
}

impl Display for Datatype {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Datatype: {}", joined(self.datatypes()))
    }
}
