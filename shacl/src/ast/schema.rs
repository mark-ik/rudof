use crate::ast::node_expr::ASTNodeExpr;
use crate::ast::rule::ASTRules;
use crate::ast::shape::ASTShape;
use crate::types::{Functions, TypeProperties};
use prefixmap::PrefixMap;
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use std::collections::HashMap;
use std::collections::hash_map::IntoIter;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, Default)]
pub struct ASTSchema {
    // imports: Vec<IriS>
    // entailments: Vec<IriS>
    shapes: HashMap<Object, ASTShape>,
    prefixmap: PrefixMap,
    base: Option<IriS>,
    custom_component_definitions: Vec<(Object, IriS, Object)>,
    type_properties: TypeProperties,
    functions: Functions<ASTNodeExpr>,
    rules: ASTRules,
}

impl ASTSchema {
    pub fn new() -> Self {
        ASTSchema {
            shapes: HashMap::new(),
            prefixmap: PrefixMap::new(),
            base: None,
            custom_component_definitions: Vec::new(),
            type_properties: TypeProperties::default(),
            functions: Functions::new(),
            rules: ASTRules::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    #[must_use]
    pub fn with_prefixmap(mut self, prefixmap: PrefixMap) -> Self {
        self.prefixmap = prefixmap;
        self
    }

    #[must_use]
    pub fn with_shapes(mut self, shapes: HashMap<Object, ASTShape>) -> Self {
        self.shapes = shapes;
        self
    }

    pub(crate) fn with_custom_component_definitions(mut self, triples: Vec<(Object, IriS, Object)>) -> Self {
        self.custom_component_definitions = triples;
        self
    }

    pub(crate) fn custom_component_definitions(&self) -> &[(Object, IriS, Object)] {
        &self.custom_component_definitions
    }

    pub(crate) fn with_type_properties(mut self, type_properties: TypeProperties) -> Self {
        self.type_properties = type_properties;
        self
    }

    pub(crate) fn type_properties(&self) -> &TypeProperties {
        &self.type_properties
    }

    #[must_use]
    pub fn with_functions(mut self, functions: Functions<ASTNodeExpr>) -> Self {
        self.functions = functions;
        self
    }

    /// The functions that the shapes graph defines for its node expressions.
    pub fn functions(&self) -> &Functions<ASTNodeExpr> {
        &self.functions
    }

    #[must_use]
    pub fn with_rules(mut self, rules: ASTRules) -> Self {
        self.rules = rules;
        self
    }

    /// The SHACL inference rules of the shapes graph.
    pub fn rules(&self) -> &ASTRules {
        &self.rules
    }

    pub fn prefixmap(&self) -> &PrefixMap {
        &self.prefixmap
    }

    pub fn base(&self) -> Option<&IriS> {
        self.base.as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Object, &ASTShape)> {
        // `self.shapes` is a `HashMap`, whose iteration order is randomized per process.
        // Shape registration order feeds into dependency-graph construction (see
        // `IRSchema::compile`), so we sort by a canonical string form here to make that
        // order reproducible across runs.
        let mut entries: Vec<(&Object, &ASTShape)> = self.shapes.iter().collect();
        entries.sort_by_key(|(a, _)| a.to_string());
        entries.into_iter()
    }

    pub fn get_shape(&self, sref: &Object) -> Option<&ASTShape> {
        self.shapes.get(sref)
    }
}

impl IntoIterator for ASTSchema {
    type Item = (Object, ASTShape);
    type IntoIter = IntoIter<Object, ASTShape>;

    fn into_iter(self) -> Self::IntoIter {
        self.shapes.into_iter()
    }
}

impl Display for ASTSchema {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        for (id, shape) in self.shapes.iter() {
            writeln!(f, "{id} -> {shape}")?;
        }
        Ok(())
    }
}
