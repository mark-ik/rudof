use crate::error::ValidationError;
use crate::validator::engine::Stop;
use crate::validator::nodes::FocusNodes;
use rudof_rdf::rdf_core::Rdf;
use std::collections::HashMap;
use std::fmt::{Display, Formatter};

pub struct ValueNodes<RDF: Rdf> {
    map: HashMap<RDF::Term, FocusNodes<RDF>>,
    stop: Option<Stop>,
}

impl<RDF: Rdf> ValueNodes<RDF> {
    pub fn new(map: HashMap<RDF::Term, FocusNodes<RDF>>) -> Self {
        Self { map, stop: None }
    }

    #[must_use]
    pub(crate) fn with_stop(mut self, stop: Option<&Stop>) -> Self {
        self.stop = stop.cloned();
        self
    }

    /// An error if the validation has to end. A focus node can have any number of value nodes, so a
    /// constraint asks for each of them.
    pub(crate) fn check_stop(&self) -> Result<(), ValidationError> {
        self.stop.as_ref().map_or(Ok(()), Stop::check)
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&RDF::Term, &FocusNodes<RDF>)> {
        self.map.iter()
    }
}

impl<RDF: Rdf> FromIterator<(RDF::Term, FocusNodes<RDF>)> for ValueNodes<RDF> {
    fn from_iter<T: IntoIterator<Item = (RDF::Term, FocusNodes<RDF>)>>(iter: T) -> Self {
        Self::new(HashMap::from_iter(iter))
    }
}

impl<RDF: Rdf> Display for ValueNodes<RDF> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ValueNodes[{}]",
            self.map
                .iter()
                .map(|(node, vnodes)| format!("{node} -> {vnodes}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}
