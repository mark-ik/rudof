use crate::ir::shape_label_idx::ShapeLabelIdx;
use std::fmt::{Display, Formatter};

/// sh:memberShape specifies the condition that each value node is a SHACL list
/// whose members conform to the given node shape.
///
/// https://www.w3.org/TR/shacl12-core/#MemberShapeConstraintComponent
#[derive(Debug, Clone)]
pub struct MemberShape {
    shape: ShapeLabelIdx,
}

impl MemberShape {
    pub fn new(shape: ShapeLabelIdx) -> Self {
        MemberShape { shape }
    }

    pub fn shape(&self) -> &ShapeLabelIdx {
        &self.shape
    }
}

impl Display for MemberShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "MemberShape [{}]", self.shape())
    }
}
