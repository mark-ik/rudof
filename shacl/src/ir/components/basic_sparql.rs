use crate::types::MessageMap;
use prefixmap::PrefixMap;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

/// The component and parameter values selected by the shapes graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparqlInvocation {
    pub component: IriS,
    pub ask: bool,
    /// Parameter name to its path and optional value. An absent optional
    /// value still reserves the name during SHACL query validation.
    pub parameters: BTreeMap<String, (IriS, Option<Object>)>,
}

#[derive(Debug, Clone)]
pub struct BasicSparql {
    source: Option<Object>,
    invocation: Option<SparqlInvocation>,
    select: String,
    message: Option<MessageMap>,
    deactivated: Option<bool>,
    prefixes: Option<PrefixMap>,
}

impl BasicSparql {
    pub fn new(select: String) -> Self {
        Self {
            source: None,
            invocation: None,
            select,
            message: None,
            deactivated: None,
            prefixes: None,
        }
    }

    #[must_use]
    pub fn with_invocation(mut self, invocation: SparqlInvocation) -> Self {
        self.invocation = Some(invocation);
        self
    }

    pub fn invocation(&self) -> Option<&SparqlInvocation> {
        self.invocation.as_ref()
    }

    #[must_use]
    pub fn with_message(mut self, message: Option<MessageMap>) -> Self {
        self.message = message;
        self
    }

    #[must_use]
    pub fn with_source(mut self, source: Object) -> Self {
        self.source = Some(source);
        self
    }

    pub fn source(&self) -> Option<&Object> {
        self.source.as_ref()
    }

    #[must_use]
    pub fn with_deactivated(mut self, deactivated: Option<bool>) -> Self {
        self.deactivated = deactivated;
        self
    }

    #[must_use]
    pub fn with_prefixes(mut self, prefixes: Option<PrefixMap>) -> Self {
        self.prefixes = prefixes;
        self
    }

    pub fn select(&self) -> &String {
        &self.select
    }

    pub fn message(&self) -> Option<&MessageMap> {
        self.message.as_ref()
    }

    pub fn deactivated(&self) -> Option<bool> {
        self.deactivated
    }

    pub fn prefixes(&self) -> Option<&PrefixMap> {
        self.prefixes.as_ref()
    }
}

impl Display for BasicSparql {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Sparql: select: {}, deactivated: {:?}, message: {:?}, prefixes: {:?}",
            self.select(),
            self.deactivated(),
            self.message(),
            self.prefixes(),
        )
    }
}
