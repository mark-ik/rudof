use crate::ValidatorError;
use crate::engine::prove_deeper;
use serde::{Serialize, Serializer};
use std::fmt::Display;
use std::sync::Arc;

/// The errors inside of another error. Shapes that extend each other can give a thousand levels of them, so copies
/// share them, and whatever goes through all levels does so with enough stack.
#[derive(Debug, Clone, Serialize)]
pub struct ValidatorErrors {
    #[serde(serialize_with = "shared")]
    errs: Arc<[ValidatorError]>,
}

fn shared<S: Serializer>(errs: &Arc<[ValidatorError]>, serializer: S) -> Result<S::Ok, S::Error> {
    errs.as_ref().serialize(serializer)
}

impl Drop for ValidatorErrors {
    fn drop(&mut self) {
        let errs = std::mem::take(&mut self.errs);
        prove_deeper(|| drop(errs));
    }
}

impl ValidatorErrors {
    pub fn new(errs: Vec<ValidatorError>) -> ValidatorErrors {
        ValidatorErrors { errs: errs.into() }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, ValidatorError> {
        self.errs.iter()
    }

    /// See [`ValidatorError::without_nested_references`].
    pub(crate) fn without_nested_references(&self) -> ValidatorErrors {
        let errs = self.errs.iter().map(ValidatorError::without_nested_references);
        prove_deeper(|| ValidatorErrors::new(errs.collect()))
    }
}

impl Display for ValidatorErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        prove_deeper(|| self.errs.iter().try_for_each(|err| writeln!(f, "  {err}")))
    }
}
