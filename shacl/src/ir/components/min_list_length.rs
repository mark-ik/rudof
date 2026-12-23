use std::fmt::{Display, Formatter};

/// sh:minListLength specifies the condition that each value node is a SHACL
/// list with at least that many members.
///
/// https://www.w3.org/TR/shacl12-core/#MinListLengthConstraintComponent
#[derive(Debug, Clone)]
pub struct MinListLength {
    min_list_length: usize,
}

impl MinListLength {
    pub fn new(min_list_length: usize) -> Self {
        MinListLength { min_list_length }
    }

    pub fn min_list_length(&self) -> usize {
        self.min_list_length
    }
}

impl Display for MinListLength {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "MinListLength: {}", self.min_list_length())
    }
}
