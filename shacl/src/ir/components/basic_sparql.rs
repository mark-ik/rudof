#[cfg(feature = "sparql-constraints")]
use crate::ast::ASTNodeExpr;
#[cfg(feature = "sparql-constraints")]
use crate::error::ValidationError;
#[cfg(feature = "sparql-constraints")]
use crate::sparql::{PreboundQuery, prefix_header};
#[cfg(feature = "sparql-constraints")]
use crate::types::Functions;
use crate::types::MessageMap;
use prefixmap::PrefixMap;
use rudof_iri::IriS;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::SHACLPath;
use rudof_rdf::rdf_core::term::Object;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
#[cfg(feature = "sparql-constraints")]
use std::sync::Arc;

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
    #[cfg(feature = "sparql-constraints")]
    query: Option<Arc<PreboundQuery>>,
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
            #[cfg(feature = "sparql-constraints")]
            query: None,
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

    /// The functions of the shapes graph that the query calls.
    pub(crate) fn functions(&self) -> Vec<&IriS> {
        #[cfg(feature = "sparql-constraints")]
        return self.query.iter().flat_map(|query| query.functions()).collect();
        #[cfg(not(feature = "sparql-constraints"))]
        Vec::new()
    }
}

#[cfg(feature = "sparql-constraints")]
impl BasicSparql {
    /// Parses the query for a shape with the path `path`, if it has one, and keeps it for
    /// [`Self::query`].
    pub(crate) fn prepare(
        &mut self,
        path: Option<&SHACLPath>,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<(), ValidationError> {
        self.query = Some(Arc::new(self.parse_query(path, functions)?));
        Ok(())
    }

    /// The parsed query, if the constraint is a part of a compiled shape.
    pub(crate) fn query(&self) -> Option<&Arc<PreboundQuery>> {
        self.query.as_ref()
    }

    pub(crate) fn parse_query(
        &self,
        path: Option<&SHACLPath>,
        functions: &Functions<ASTNodeExpr>,
    ) -> Result<PreboundQuery, ValidationError> {
        let header = self.prefixes().map(prefix_header).unwrap_or_default();
        let text = format!("{header}{}", self.select);
        let invocation = self.invocation();
        let ask = invocation.is_some_and(|invocation| invocation.ask);
        let parameters = invocation.iter().flat_map(|invocation| invocation.parameters.keys());
        let parameters: Vec<_> = parameters.map(String::as_str).collect();
        PreboundQuery::of_constraint(&text, ask, &parameters, path, functions)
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
