//! Terms of a graph as the terms that SPARQL is evaluated with, and back.
//!
//! An [`Object`] would change how some literals are written, such as `"1"^^xsd:boolean` into `true`.

use prefixmap::IriRef;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::{ConcreteLiteral, Literal};
use rudof_rdf::rdf_core::{RDFError, Rdf};

pub(crate) fn to_oxrdf<RDF: Rdf>(term: &RDF::Term) -> Result<oxrdf::Term, RDFError> {
    if let Ok(literal) = RDF::term_as_literal(term)
        && literal.lang().is_none()
        && let Ok(datatype) = literal.datatype().get_iri()
    {
        let datatype = oxrdf::NamedNode::new_unchecked(datatype.as_str());
        return Ok(oxrdf::Literal::new_typed_literal(literal.lexical_form(), datatype).into());
    }
    Ok(RDF::term_as_object(term)?.into())
}

pub(crate) fn from_oxrdf<RDF: Rdf>(term: oxrdf::Term) -> Result<RDF::Term, RDFError> {
    let object = match term {
        oxrdf::Term::Literal(literal) if literal.language().is_none() => {
            let datatype = literal.datatype();
            Object::Literal(if datatype == oxrdf::vocab::xsd::STRING {
                ConcreteLiteral::str(literal.value())
            } else {
                ConcreteLiteral::DatatypeLiteral {
                    datatype: IriRef::iri(IriS::new_unchecked(datatype.as_str())),
                    lexical_form: literal.value().to_owned(),
                }
            })
        },
        term => Object::try_from(term)?,
    };
    Ok(RDF::object_as_term(&object))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rudof_rdf::rdf_impl::OxigraphInMemory;

    #[test]
    fn terms_keep_the_way_they_are_written() {
        for term in [
            "<urn:a>",
            "_:a",
            "\"a\"",
            "\"a\"@en",
            "\"a\"@en--ltr",
            "\"1\"^^<http://www.w3.org/2001/XMLSchema#boolean>",
            "\"01\"^^<http://www.w3.org/2001/XMLSchema#integer>",
            "\"2026-12-23T00:00:00.000Z\"^^<http://www.w3.org/2001/XMLSchema#dateTime>",
            "\"a\"^^<http://www.w3.org/2001/XMLSchema#integer>",
            "\"a\"^^<urn:d>",
            "<<( <urn:s> <urn:p> \"01\"^^<http://www.w3.org/2001/XMLSchema#integer> )>>",
        ] {
            let node: oxrdf::Term = term.parse().unwrap();
            assert_eq!(to_oxrdf::<OxigraphInMemory>(&node).unwrap(), node);
            assert_eq!(from_oxrdf::<OxigraphInMemory>(node.clone()).unwrap(), node);
        }
    }
}
