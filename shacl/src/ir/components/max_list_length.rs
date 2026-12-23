use std::fmt::{Display, Formatter};

/// sh:maxListLength specifies the condition that each value node is a SHACL
/// list with at most that many members.
///
/// https://www.w3.org/TR/shacl12-core/#MaxListLengthConstraintComponent
#[derive(Debug, Clone)]
pub struct MaxListLength {
    max_list_length: usize,
}

impl MaxListLength {
    pub fn new(max_list_length: usize) -> Self {
        MaxListLength { max_list_length }
    }

    pub fn max_list_length(&self) -> usize {
        self.max_list_length
    }
}

impl Display for MaxListLength {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "MaxListLength: {}", self.max_list_length())
    }
}
