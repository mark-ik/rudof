//! What a validation does where the editions of SHACL disagree.

use crate::types::Severity;
use crate::validator::report::{ValidationOutcome, ValidationResult};
use rudof_iri::IriS;
use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};
use std::str::FromStr;
use std::sync::Arc;

/// The edition of SHACL to follow where two of them disagree.
///
/// [SHACL 1.0](https://www.w3.org/TR/shacl/) and
/// [SHACL 1.2](https://www.w3.org/TR/shacl12-core/) give different answers for:
///
/// - a `VALUES` clause in a SPARQL constraint. 1.0 refuses every one, 1.2 only those that
///   bind a pre-bound variable.
/// - a subquery that does not project a pre-bound variable. 1.0 refuses it.
/// - the variables `$shapesGraph` and `$currentShape` of a SPARQL constraint. 1.0 pre-binds them,
///   and in 1.2 they are variables like any other.
/// - a result that is less severe than `sh:Info`, or whose severity is an IRI of the shapes
///   graph's own. In 1.0 the data does not conform, in 1.2 it does.
///
/// What only 1.2 defines works with both.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ShaclEdition {
    #[serde(rename = "1.0")]
    V1_0,
    #[default]
    #[serde(rename = "1.2")]
    V1_2,
}

impl Display for ShaclEdition {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ShaclEdition::V1_0 => write!(f, "1.0"),
            ShaclEdition::V1_2 => write!(f, "1.2"),
        }
    }
}

impl FromStr for ShaclEdition {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "1.0" => Ok(ShaclEdition::V1_0),
            "1.2" => Ok(ShaclEdition::V1_2),
            other => Err(format!("Unknown SHACL edition '{other}', expected '1.0' or '1.2'")),
        }
    }
}

/// The severities that keep data from conforming, the *conformance-disallow set* of
/// [SHACL 1.2](https://www.w3.org/TR/shacl12-core/#conformanceDisallows).
///
/// It decides `sh:conforms`, and also whether a node conforms to a shape that another one
/// refers to, such as the value of `sh:node`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConformanceDisallows {
    /// Every severity, as in SHACL 1.0.
    All,
    /// `sh:Violation`, `sh:Warning` and `sh:Info`, the default of SHACL 1.2.
    Default,
    /// Exactly these.
    Only(Arc<[Severity]>),
}

impl ConformanceDisallows {
    /// The set that `edition` defines.
    pub fn of_edition(edition: ShaclEdition) -> Self {
        match edition {
            ShaclEdition::V1_0 => ConformanceDisallows::All,
            ShaclEdition::V1_2 => ConformanceDisallows::Default,
        }
    }

    pub fn contains(&self, severity: &Severity) -> bool {
        match self {
            ConformanceDisallows::All => true,
            ConformanceDisallows::Default => {
                matches!(severity, Severity::Violation | Severity::Warning | Severity::Info)
            },
            ConformanceDisallows::Only(severities) => severities.contains(severity),
        }
    }

    /// A severity that keeps a node from conforming, if there is one.
    pub(crate) fn most_severe(&self) -> Severity {
        match self {
            ConformanceDisallows::Only(severities) if !self.contains(&Severity::Violation) => {
                severities.first().cloned().unwrap_or(Severity::Violation)
            },
            _ => Severity::Violation,
        }
    }

    /// Whether none of the results of `outcome` has a disallowed severity.
    pub fn conforms(&self, outcome: &ValidationOutcome) -> bool {
        self.disallowed(outcome).next().is_none()
    }

    /// The results of `outcome` that keep their focus node from conforming.
    pub fn disallowed<'a>(&'a self, outcome: &'a ValidationOutcome) -> impl Iterator<Item = &'a ValidationResult> {
        outcome.violations().iter().filter(|r| self.contains(r.severity()))
    }

    /// The values of `sh:conformanceDisallows` that a report has to list, which are none for
    /// the default set of SHACL 1.2. SHACL 1.0 has no such property.
    pub fn reported(&self) -> Vec<IriS> {
        match self {
            ConformanceDisallows::All | ConformanceDisallows::Default => Vec::new(),
            ConformanceDisallows::Only(severities) => severities.iter().map(IriS::from).collect(),
        }
    }
}

impl From<Vec<Severity>> for ConformanceDisallows {
    fn from(severities: Vec<Severity>) -> Self {
        ConformanceDisallows::Only(severities.into())
    }
}

/// The rules that a validation follows, which the processor sets from `ShaclConfig`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditionRules {
    pub edition: ShaclEdition,
    pub disallows: ConformanceDisallows,
}

impl EditionRules {
    /// The rules of `edition`, with its own conformance-disallow set.
    pub fn of(edition: ShaclEdition) -> Self {
        Self {
            edition,
            disallows: ConformanceDisallows::of_edition(edition),
        }
    }
}

impl Default for EditionRules {
    fn default() -> Self {
        Self::of(ShaclEdition::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rudof_rdf::rdf_core::term::Object;

    fn outcome(severities: &[Severity]) -> ValidationOutcome {
        let node = Object::iri(IriS::new_unchecked("http://example.org/n"));
        ValidationOutcome::from_violations(
            severities
                .iter()
                .map(|s| ValidationResult::new(node.clone(), node.clone(), s.clone()))
                .collect(),
        )
    }

    #[test]
    fn shacl_1_0_disallows_every_severity() {
        let set = ConformanceDisallows::of_edition(ShaclEdition::V1_0);
        let own = Severity::Generic(IriS::new_unchecked("http://example.org/Minor"));
        assert!(set.conforms(&outcome(&[])));
        assert!(!set.conforms(&outcome(&[Severity::Debug])));
        assert!(!set.conforms(&outcome(&[own])));
    }

    #[test]
    fn shacl_1_2_disallows_violation_warning_and_info() {
        let set = ConformanceDisallows::of_edition(ShaclEdition::V1_2);
        let own = Severity::Generic(IriS::new_unchecked("http://example.org/Minor"));
        assert!(set.conforms(&outcome(&[Severity::Debug, Severity::Trace, own])));
        for severity in [Severity::Violation, Severity::Warning, Severity::Info] {
            assert!(!set.conforms(&outcome(&[Severity::Debug, severity])));
        }
        assert!(set.reported().is_empty());
    }

    #[test]
    fn a_set_of_the_callers_own_is_reported() {
        let set = ConformanceDisallows::from(vec![Severity::Violation]);
        assert!(set.conforms(&outcome(&[Severity::Warning])));
        assert!(!set.conforms(&outcome(&[Severity::Warning, Severity::Violation])));
        assert_eq!(set.reported(), [IriS::from(Severity::Violation)]);
    }

    #[test]
    fn editions_by_name() {
        for edition in [ShaclEdition::V1_0, ShaclEdition::V1_2] {
            assert_eq!(edition.to_string().parse(), Ok(edition));
        }
        assert!("1.1".parse::<ShaclEdition>().is_err());
    }
}
