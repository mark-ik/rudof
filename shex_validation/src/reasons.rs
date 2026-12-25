use crate::Reason;
use crate::engine::prove_deeper;
use std::fmt::Display;
use std::sync::Arc;

/// The reasons inside of another reason, kept like [`ValidatorErrors`](crate::ValidatorErrors).
#[derive(Debug, Clone)]
pub struct Reasons {
    reasons: Arc<[Reason]>,
}

impl Drop for Reasons {
    fn drop(&mut self) {
        let reasons = std::mem::take(&mut self.reasons);
        prove_deeper(|| drop(reasons));
    }
}

impl Reasons {
    pub fn new(reasons: Vec<Reason>) -> Reasons {
        Reasons {
            reasons: reasons.into(),
        }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Reason> {
        self.reasons.iter()
    }
}

impl Display for Reasons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        prove_deeper(|| self.reasons.iter().try_for_each(|reason| writeln!(f, "  {reason}")))
    }
}
