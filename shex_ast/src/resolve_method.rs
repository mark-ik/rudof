use crate::ir::ast2ir::find_schema_rotating_formats;
use crate::{SchemaIRError, ShExFormat, ast::Schema};
use rudof_iri::IriS;
use std::collections::HashMap;
use std::sync::Arc;

/// Method employed to resolve imports when ghessing the format of an import
#[derive(Debug, Clone)]
pub enum ResolveMethod {
    RotatingFormats(Vec<ShExFormat>),
    ByGuessingExtension,
    ByContentNegotiation,
    /// Only these schemas can be imported, by their address. No file and no server is asked for others.
    Given(Arc<HashMap<IriS, Schema>>),
}

impl ResolveMethod {
    /// The schema at an address that another one imports.
    pub fn imported(&self, iri: &IriS, base: Option<&IriS>) -> Result<Schema, Box<SchemaIRError>> {
        match self {
            ResolveMethod::RotatingFormats(formats) => find_schema_rotating_formats(iri, formats.clone(), base),
            ResolveMethod::ByGuessingExtension => todo!(),
            ResolveMethod::ByContentNegotiation => todo!(),
            ResolveMethod::Given(schemas) => schemas
                .get(iri)
                .cloned()
                .ok_or_else(|| Box::new(SchemaIRError::ImportNotGiven { iri: iri.clone() })),
        }
    }
}

impl Default for ResolveMethod {
    fn default() -> Self {
        ResolveMethod::RotatingFormats(vec![ShExFormat::ShExC, ShExFormat::ShExJ])
    }
}
