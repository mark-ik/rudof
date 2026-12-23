use crate::ir::IRSchema;
use crate::rdf::error::ShaclWriterError;
use rudof_rdf::rdf_core::{BuildRDF, RDFFormat};
use std::io::Write;

pub struct ShaclWriter<RDF: BuildRDF> {
    rdf: RDF,
}

impl<RDF: BuildRDF> ShaclWriter<RDF> {
    pub fn new() -> Self {
        Self { rdf: RDF::empty() }
    }

    pub fn register(&mut self, ir: &IRSchema) -> Result<(), ShaclWriterError> {
        self.rdf = ir.build_graph()?;
        Ok(())
    }

    pub fn serialize<W: Write>(&self, format: &RDFFormat, writer: &mut W) -> Result<(), ShaclWriterError> {
        self.rdf
            .serialize(format, writer)
            .map_err(ShaclWriterError::from_rdf_err::<RDF>)
    }
}

impl<RDF: BuildRDF> Default for ShaclWriter<RDF> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{ASTComponent, ASTPropertyShape, ASTShape};
    use crate::ir::IRComponent;
    use crate::ir::error::IRError;
    use crate::rdf::ShaclParser;
    use crate::types::ClosedValue;
    use rudof_iri::{IriS, iri};
    use rudof_rdf::rdf_core::SHACLPath;
    use rudof_rdf::rdf_core::term::Object;
    use rudof_rdf::rdf_impl::{OxigraphInMemory, ReaderMode};

    const SHAPES: &str = r#"
        @prefix :    <http://example.org/> .
        @prefix sh:  <http://www.w3.org/ns/shacl#> .

        :TestShape a sh:NodeShape ;
            sh:property :TestShape-property1 .

        :TestShape-property1
            sh:path ( :a :b ) ;
            sh:subsetOf [ sh:inversePath :c ] ;
            sh:nodeKind sh:Literal .
    "#;

    fn property_shape(shapes: &str) -> ASTPropertyShape {
        let graph = OxigraphInMemory::from_str(shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap();
        let ast = ShaclParser::new(graph).parse().unwrap();
        let id = Object::iri(iri!("http://example.org/TestShape-property1"));
        match ast.get_shape(&id).unwrap() {
            ASTShape::PropertyShape(ps) => (**ps).clone(),
            _ => unreachable!(),
        }
    }

    /// The writer used to write one triple for each member of a list, and literals without their datatype.
    #[test]
    fn lists_and_literals_survive_a_serialization_round_trip() {
        let shapes = r#"
            @prefix :    <http://example.org/> .
            @prefix sh:  <http://www.w3.org/ns/shacl#> .

            :S a sh:NodeShape ; sh:closed true ; sh:ignoredProperties ( :a :b ) .
            :TestShape-property1 a sh:PropertyShape ; sh:path :p ;
                sh:in ( 1 "one"@en "eins"@de :one ) ; sh:languageIn ( "en" "de" ) ; sh:minInclusive 1.5 ;
                sh:or ( :S :T ) ; sh:and ( :T :S ) ; sh:xone ( :S :T :U ) ;
                sh:class :C, ( :D :E ) ; sh:datatype ( :d :e ) ; sh:nodeKind ( sh:IRI sh:TripleTerm ) ;
                sh:equals ( :p :q ) ; sh:disjoint [ sh:inversePath :p ] ; sh:lessThan :q, ( :q :r ) ;
                sh:lessThanOrEquals [ sh:alternativePath ( :q :r ) ] ; sh:singleLine true ;
                sh:memberShape :T, :U ; sh:minListLength 0 ; sh:maxListLength 2 ; sh:uniqueMembers false ;
                sh:someValue :T ; sh:rootClass :C, ( :D :E ) ; sh:uniqueValuesFor :p, ( :q :r ) ;
                sh:reifierShape :T, :U ; sh:reificationRequired true .
            :T a sh:NodeShape . :U a sh:NodeShape .
        "#;
        let mut before = property_shape(shapes).components().clone();
        let mut after = property_shape(&rewritten(shapes)).components().clone();
        before.sort_by_key(ToString::to_string);
        after.sort_by_key(ToString::to_string);
        assert_eq!(before, after);

        let ignored = |shapes: &str| {
            let graph = OxigraphInMemory::from_str(shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap();
            let ast = ShaclParser::new(graph).parse().unwrap();
            match ast.get_shape(&Object::iri(iri!("http://example.org/S"))).unwrap() {
                ASTShape::NodeShape(ns) => ns.components().clone(),
                _ => unreachable!(),
            }
        };
        assert_eq!(ignored(shapes), ignored(&rewritten(shapes)));
    }

    #[test]
    fn conditions_survive_a_serialization_round_trip() {
        let shapes = "
            @prefix :    <http://example.org/> .
            @prefix sh:  <http://www.w3.org/ns/shacl#> .

            :TestShape a sh:NodeShape ; sh:condition :C, :D ; sh:property :TestShape-property1 .
            :TestShape-property1 a sh:PropertyShape ; sh:path :p ; sh:condition :D .
            :C a sh:NodeShape . :D a sh:NodeShape .
        ";
        let ids = |names: &[&str]| -> Vec<Object> {
            let iri = |name| Object::iri(IriS::new_unchecked(&format!("http://example.org/{name}")));
            names.iter().map(iri).collect()
        };
        for shapes in [shapes, &rewritten(shapes)] {
            assert_eq!(*property_shape(shapes).conditions(), ids(&["D"]));
            let graph = OxigraphInMemory::from_str(shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap();
            let ast = ShaclParser::new(graph).parse().unwrap();
            match ast.get_shape(&ids(&["TestShape"])[0]).unwrap() {
                ASTShape::NodeShape(ns) => assert_eq!(*ns.conditions(), ids(&["C", "D"])),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn a_shape_closed_by_types_allows_the_same_after_a_serialization_round_trip() {
        let shapes = "
            @prefix :    <http://example.org/> .
            @prefix sh:  <http://www.w3.org/ns/shacl#> .
            @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .

            :S a sh:NodeShape ; sh:closed sh:ByTypes ; sh:ignoredProperties ( :i ) .
            :A a rdfs:Class ; rdfs:subClassOf :B . :B a rdfs:Class .
            :T a sh:NodeShape ; sh:targetClass :B ; sh:property [ sh:path :p ] ; sh:node :U .
            :U a sh:NodeShape ; sh:property [ sh:path :q ] .
        ";
        let node = |name: &str| Object::iri(IriS::new_unchecked(&format!("http://example.org/{name}")));
        for shapes in [shapes, &rewritten(shapes)] {
            let schema = compiled(shapes);
            let mut properties: Vec<_> = schema.type_properties().of(&node("A")).unwrap().iter().collect();
            properties.sort();
            assert_eq!(
                properties,
                [&iri!("http://example.org/p"), &iri!("http://example.org/q")]
            );
            let IRComponent::Closed(closed) = &schema.get_shape(&node("S")).unwrap().components()[0] else {
                unreachable!()
            };
            assert_eq!(closed.closed(), ClosedValue::ByTypes);
            assert_eq!(*closed.ignored_properties(), [iri!("http://example.org/i")]);
        }
    }

    fn compiled(shapes: &str) -> IRSchema {
        let graph = OxigraphInMemory::from_str(shapes, &RDFFormat::Turtle, None, &ReaderMode::default()).unwrap();
        let ast = ShaclParser::new(graph).parse().unwrap();
        ast.try_into().map_err(|e: IRError| e.to_string()).unwrap()
    }

    fn rewritten(shapes: &str) -> String {
        let ir = compiled(shapes);
        let mut writer: ShaclWriter<OxigraphInMemory> = ShaclWriter::new();
        writer.register(&ir).unwrap();
        let mut serialized = Vec::new();
        writer.serialize(&RDFFormat::Turtle, &mut serialized).unwrap();
        String::from_utf8(serialized).unwrap()
    }

    /// Composite property paths used to abort the IR writer with `unimplemented!()`,
    /// both for `sh:path` and for the SHACL 1.2 `sh:subsetOf` parameter.
    #[test]
    fn composite_paths_survive_a_serialization_round_trip() {
        let before = property_shape(SHAPES);

        let after = property_shape(&rewritten(SHAPES));

        let expected_path = SHACLPath::sequence(vec![
            SHACLPath::iri(iri!("http://example.org/a")),
            SHACLPath::iri(iri!("http://example.org/b")),
        ]);
        assert_eq!(*before.path(), expected_path);
        assert_eq!(*after.path(), expected_path);

        let subset_of = |ps: &ASTPropertyShape| {
            ps.components()
                .iter()
                .find_map(|c| match c {
                    ASTComponent::SubsetOf(path) => Some(path.clone()),
                    _ => None,
                })
                .expect("sh:subsetOf component lost")
        };
        let expected_subset_of = SHACLPath::inverse(SHACLPath::iri(iri!("http://example.org/c")));
        assert_eq!(subset_of(&before), expected_subset_of);
        assert_eq!(subset_of(&after), expected_subset_of);

        // sh:nodeKind used to be written with the sh:datatype predicate
        assert!(
            after
                .components()
                .iter()
                .any(|c| matches!(c, ASTComponent::NodeKind(_))),
            "sh:nodeKind lost on round trip: {:?}",
            after.components()
        );
    }
}
