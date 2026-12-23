//! What `sh:closed sh:ByTypes` needs to know about the shapes graph:
//! <https://www.w3.org/TR/shacl12-core/#ClosedConstraintComponent>

use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::{RdfVocab, RdfsVocab};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The properties that the shapes graph declares for its classes and shapes. Empty if no shape is closed by types.
#[derive(Debug, Clone, Default)]
pub(crate) struct TypeProperties {
    nodes: HashMap<Object, TypeNode>,
}

/// A class or a shape of the shapes graph.
#[derive(Debug, Clone, Default)]
pub(crate) struct TypeNode {
    pub(crate) is_class: bool,
    /// The paths of its property shapes that are IRIs.
    pub(crate) properties: Vec<IriS>,
    pub(crate) superclasses: Vec<Object>,
    /// The shapes that target it, if it is a class, and the values of its `sh:node`, if it is a node shape.
    pub(crate) shapes: Vec<Object>,
    /// Its properties and those of all classes and shapes that can be reached from it, once they have been needed.
    reachable: OnceLock<HashSet<IriS>>,
}

impl TypeProperties {
    pub(crate) fn node(&mut self, node: Object) -> &mut TypeNode {
        self.nodes.entry(node).or_default()
    }

    /// The properties that the instances of `class` can have.
    pub(crate) fn of(&self, class: &Object) -> Option<&HashSet<IriS>> {
        let node = self.nodes.get(class)?;
        Some(node.reachable.get_or_init(|| self.collect(class)))
    }

    fn collect(&self, class: &Object) -> HashSet<IriS> {
        let mut properties = HashSet::new();
        let mut seen = HashSet::new();
        let mut pending = vec![class];
        while let Some(name) = pending.pop() {
            if seen.insert(name)
                && let Some(node) = self.nodes.get(name)
            {
                properties.extend(node.properties.iter().cloned());
                pending.extend(node.superclasses.iter().chain(&node.shapes));
            }
        }
        properties
    }

    /// The triples that declare the classes. The shapes declare the rest.
    pub(crate) fn class_triples(&self) -> impl Iterator<Item = (&Object, IriS, Object)> {
        self.nodes
            .iter()
            .filter(|(_, node)| node.is_class)
            .flat_map(|(name, node)| {
                let class = (
                    name,
                    RdfVocab::rdf_type().clone(),
                    Object::Iri(RdfsVocab::rdfs_class().clone()),
                );
                let superclasses = node.superclasses.iter().cloned();
                std::iter::once(class).chain(
                    superclasses.map(move |superclass| (name, RdfsVocab::rdfs_subclass_of_str().clone(), superclass)),
                )
            })
    }
}
