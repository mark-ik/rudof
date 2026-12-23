use crate::ir::shape_label_idx::ShapeLabelIdx;
use std::fmt::{Display, Formatter};

/// sh:reifierShape specifies the condition that the reifiers of a value node,
/// which are those of the triple with the focus node, the path and the value
/// node, conform to the given node shape. With sh:reificationRequired, each
/// value node also needs a reifier.
///
/// https://www.w3.org/TR/shacl12-core/#ReifierShapeConstraintComponent
#[derive(Debug, Clone)]
pub struct ReifierShape {
    shape: ShapeLabelIdx,
    reification_required: bool,
}

impl ReifierShape {
    pub fn new(shape: ShapeLabelIdx, reification_required: bool) -> Self {
        ReifierShape {
            shape,
            reification_required,
        }
    }

    pub fn shape(&self) -> &ShapeLabelIdx {
        &self.shape
    }

    pub fn reification_required(&self) -> bool {
        self.reification_required
    }
}

impl Display for ReifierShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ReifierShape [{}], required: {}",
            self.shape(),
            self.reification_required
        )
    }
}
