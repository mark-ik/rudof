use crate::error::IRError;
use crate::ir::{IRSchema, Scope};
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::NeighsRDF;
use std::fmt::{Debug, Display, Formatter};

#[derive(Debug, Clone, Default)]
pub struct Empty;

impl Empty {
    pub fn new() -> Self {
        Self
    }
}

impl Empty {
    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        _: &Rdf,
        _: Option<&Rdf::Term>,
        _: &Scope<'_, Rdf::Term>,
        _: &mut dyn Engine<Rdf>,
        _: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        Ok(Vec::new())
    }
}

impl Display for Empty {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Empty")
    }
}
