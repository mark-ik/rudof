//! The prefixes that a shapes graph declares for its SPARQL queries.
//!
//! See <https://www.w3.org/TR/shacl12-sparql/#sparql-prefixes>.

use prefixmap::PrefixMap;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Triple;
use rudof_rdf::rdf_core::term::literal::Literal;
use rudof_rdf::rdf_core::vocabs::{OwlVocab, ShaclVocab, XsdVocab};
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The prefixes for the query that `node` holds: those that its values of `sh:prefixes` declare, or,
/// without one, those that the shapes graph declares for itself.
pub(crate) fn prefixes_of<RDF: FocusRDF>(rdf: &RDF, node: &RDF::Term) -> Result<PrefixMap, RDFError> {
    let mut declarations = HashSet::new();
    for graph in declaring_graphs(rdf, node)? {
        declarations.extend(rdf.objects_for(&graph, &ShaclVocab::sh_declare().into())?);
    }
    let mut namespaces: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for declaration in declarations {
        let prefix = string_at(rdf, &declaration, ShaclVocab::sh_prefix(), &[XsdVocab::XSD_STRING])?;
        let types = [XsdVocab::XSD_STRING, XsdVocab::XSD_ANY_URI];
        let namespace = string_at(rdf, &declaration, ShaclVocab::sh_namespace(), &types)?;
        namespaces.entry(prefix).or_default().insert(namespace);
    }

    let own = rdf.objects_for(node, &ShaclVocab::sh_prefixes().into())?.is_empty();
    let mut prefixes = PrefixMap::new();
    for (prefix, namespaces) in namespaces {
        if namespaces.len() == 1 {
            for namespace in namespaces {
                let namespace = IriS::new(&namespace).map_err(|e| malformed(format!("the prefix {prefix}: {e}")))?;
                prefixes.add_prefix(&prefix, namespace);
            }
        } else if !own {
            let namespaces = namespaces.into_iter().collect::<Vec<_>>().join("> and <");
            return Err(malformed(format!(
                "{node} has the prefix {prefix}: for both <{namespaces}>"
            )));
        }
        // The query did not choose the declarations of the whole graph, so an ambiguous prefix is
        // an error only if the query uses it
    }
    Ok(prefixes)
}

/// The nodes that declare the prefixes for the query that `node` holds.
pub(crate) fn declaring_graphs<RDF: FocusRDF>(rdf: &RDF, node: &RDF::Term) -> Result<HashSet<RDF::Term>, RDFError> {
    let mut names: Vec<_> = rdf
        .objects_for(node, &ShaclVocab::sh_prefixes().into())?
        .into_iter()
        .collect();
    if names.is_empty() {
        return graphs_with_prefixes(rdf);
    }
    let mut seen = HashSet::new();
    let mut graphs = HashSet::new();
    while let Some(name) = names.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        // The name can be the one of a version of the graph
        let mut named = rdf.subjects_for(&OwlVocab::owl_version_iri().into(), &name)?;
        named.insert(name);
        for graph in &named {
            let imports = rdf.objects_for(graph, &OwlVocab::owl_imports().into())?;
            names.extend(imports.into_iter().filter(|name| RDF::term_as_subject(name).is_ok()));
        }
        graphs.extend(named);
    }
    Ok(graphs)
}

/// The nodes that declare prefixes for the whole shapes graph.
fn graphs_with_prefixes<RDF: FocusRDF>(rdf: &RDF) -> Result<HashSet<RDF::Term>, RDFError> {
    let lookup_error = |e: RDF::Err| malformed(e.to_string());
    let sh = |name: &str| IriS::new_unchecked(&format!("http://www.w3.org/ns/shacl#{name}"));
    let mut graphs = HashSet::new();
    for class in [
        OwlVocab::owl_ontology(),
        sh("DataGraph"),
        sh("ShapesGraph"),
        sh("RulesGraph"),
    ] {
        let class = RDF::iris_as_term(&class);
        let instances = rdf.shacl_instances_of(&class).map_err(lookup_error)?;
        graphs.extend(instances.map(|graph| RDF::subject_as_term(&graph)));
    }
    // The W3C tests of inference rules declare prefixes on a node without a type
    if graphs.is_empty() {
        let triples = rdf
            .triples_with_predicate(&ShaclVocab::sh_declare().into())
            .map_err(lookup_error)?;
        graphs.extend(triples.map(|triple| RDF::subject_as_term(&triple.into_subject())));
    }
    Ok(graphs)
}

/// The one string that `declaration` has for `property`.
fn string_at<RDF: FocusRDF>(
    rdf: &RDF,
    declaration: &RDF::Term,
    property: IriS,
    datatypes: &[&str],
) -> Result<String, RDFError> {
    let values: Vec<_> = rdf
        .objects_for(declaration, &property.clone().into())?
        .into_iter()
        .collect();
    if let [value] = values.as_slice()
        && let Ok(literal) = RDF::term_as_literal(value)
        && literal
            .datatype()
            .get_iri()
            .is_ok_and(|iri| datatypes.contains(&iri.as_str()))
    {
        return Ok(literal.lexical_form().to_owned());
    }
    Err(malformed(format!(
        "the prefix declaration {declaration} must have one string for {property}"
    )))
}

fn malformed(msg: String) -> RDFError {
    RDFError::ParseFailError { msg }
}
