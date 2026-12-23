//! SHACL RDF
//! Contains the code that converts SHACL AST / IR to and from RDF

pub(crate) mod error;
pub(crate) mod instances;
#[cfg(test)]
mod malformed_test;
mod parameters;
mod parser;
mod parsers;
mod test;
mod type_properties;
mod writer;

pub use parser::ShaclParser;
pub(crate) use parsers::State;
pub use writer::ShaclWriter;
