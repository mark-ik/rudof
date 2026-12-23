//! The values that a shapes graph gives for `sh:in`, `sh:hasValue` and `sh:languageIn`.

use super::results;
use crate::rdf::{ShaclParser, ShaclWriter};
use rudof_rdf::rdf_core::RDFFormat;
use rudof_rdf::rdf_impl::OxigraphInMemory;

const TRIPLE_TERMS: &str = "
    :S a sh:NodeShape ; sh:targetSubjectsOf :says ; sh:property :In, :HasValue .
    :In sh:path :says ; sh:in ( <<( :s :p :o )>> \"text\" ) .
    :HasValue sh:path :says ; sh:hasValue <<( :s :p :o )>> .";

#[test]
fn a_triple_term_can_be_a_value() {
    let data = ":a :says <<( :s :p :o )>>, \"text\" . :b :says <<( :s :p :other )>> .";
    let results = results(&format!("{TRIPLE_TERMS} {data}"));
    assert_eq!(results.len(), 2, "{results:?}");
    assert!(results.iter().all(|result| result.starts_with("b ")), "{results:?}");
}

#[test]
fn a_shape_with_a_triple_term_can_be_written() {
    let schema = ShaclParser::new(super::parse(TRIPLE_TERMS)).parse().unwrap();
    let mut writer = ShaclWriter::<OxigraphInMemory>::new();
    writer.register(&schema.try_into().unwrap()).unwrap();
    let mut out = Vec::new();
    writer.serialize(&RDFFormat::NTriples, &mut out).unwrap();
    let written = String::from_utf8(out).unwrap();
    assert_eq!(written.matches("<<(").count(), 2, "{written}");
}

#[test]
fn a_language_range_covers_its_subtags_and_a_star_every_language() {
    let values = |ranges: &str| {
        results(&format!(
            ":S a sh:NodeShape ; sh:targetNode \"none\", \"en\"@en, \"us\"@en-US, \"enq\"@enq ; sh:languageIn ( {ranges} ) ."
        ))
        .len()
    };
    assert_eq!(values("\"en\""), 2);
    assert_eq!(values("\"EN-us\""), 3);
    assert_eq!(values("\"*\""), 1);
}
