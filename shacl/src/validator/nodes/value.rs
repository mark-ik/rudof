use crate::error::ValidationError;
use crate::ir::IRShape;
use crate::validator::engine::{Engine, Retention, Stop};
use crate::validator::nodes::FocusNodes;
use crate::validator::report::ValidationOutcome;
use rudof_rdf::rdf_core::{NeighsRDF, Rdf};
use std::collections::HashMap;
use std::fmt::{Display, Formatter};

pub struct ValueNodes<RDF: Rdf> {
    map: HashMap<RDF::Term, FocusNodes<RDF>>,
    stop: Option<Stop>,
    retention: Retention,
}

impl<RDF: Rdf> ValueNodes<RDF> {
    pub fn new(map: HashMap<RDF::Term, FocusNodes<RDF>>) -> Self {
        Self {
            map,
            stop: None,
            retention: Retention::default(),
        }
    }

    /// Takes over what can end the loops over these nodes: a focus node can have any number of them.
    #[must_use]
    pub(crate) fn with_limits_of(mut self, engine: &dyn Engine<RDF>) -> Self
    where
        RDF: NeighsRDF,
    {
        self.stop = engine.stop().cloned();
        self.retention = engine.retention();
        self
    }

    /// An error if the validation has to end.
    pub(crate) fn check_stop(&self) -> Result<(), ValidationError> {
        self.stop.as_ref().map_or(Ok(()), Stop::check)
    }

    /// An error if the validation has to end, or if `outcome` alone has too many results.
    pub(crate) fn check_limits(&self, shape: &IRShape, outcome: &ValidationOutcome) -> Result<(), ValidationError> {
        self.check_stop()?;
        match self.retention.max_results {
            Some(max) if outcome.violations().len() > max => {
                Err(ValidationError::TooManyResults(shape.id().to_string(), max))
            },
            _ => Ok(()),
        }
    }

    /// Whether anyone reads the evidences for the nodes that conform.
    pub(crate) fn keeps_evidences(&self) -> bool {
        self.retention.store_evidences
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
