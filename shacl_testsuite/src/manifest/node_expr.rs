use crate::TestSuiteError;
use crate::manifest::{Manifest, ManifestEntry, ManifestGraph};
use oxrdf::{NamedOrBlankNode, Term};
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::{RdfsVocab, ShaclTestVocab, TestManifestVocab};
use rudof_rdf::rdf_core::{Any, NeighsRDF};
use shacl::ast::ASTNodeExpr;
use shacl::ir::{IRNodeExpr, IRSchema, Scope};
use shacl::rdf::ShaclParser;
use shacl::validator::RecursionSemantics;
use shacl::validator::engine::NativeEngine;
use std::collections::HashMap;

/// A manifest for `sht:EvalNodeExpr` tests
pub type NodeExprManifest = Manifest<NodeExprTest>;

/// What the evaluation of a node expression produces
#[derive(Debug)]
pub enum NodeExprResult {
    /// The output nodes
    Nodes(Vec<Term>),
    /// An evaluation failure, with its reason if it is known
    Failure(Option<String>),
}

/// One `sht:EvalNodeExpr` test case
pub struct NodeExprTest {
    pub label: String,
    pub node_expr: Term,
    pub fnode: Option<Term>,
    pub scope: HashMap<String, Term>,
    pub ignore_order: bool,
    pub expected: NodeExprResult,
}

impl NodeExprTest {
    /// Whether `actual` is the result that the test expects
    pub fn accepts(&self, actual: &NodeExprResult) -> bool {
        match (&self.expected, actual) {
            (NodeExprResult::Nodes(expected), NodeExprResult::Nodes(actual)) => {
                let nodes = |nodes: &[Term]| {
                    let mut nodes = nodes.iter().map(comparable).collect::<Vec<_>>();
                    if self.ignore_order {
                        nodes.sort();
                    }
                    nodes
                };
                nodes(expected) == nodes(actual)
            },
            (NodeExprResult::Failure(_), NodeExprResult::Failure(_)) => true,
            _ => false,
        }
    }
}

/// `node`, without the difference between two ways to write one number: SPARQL does not say whether
/// `CEIL(3.5)` is written as `4` or as `4.0`
fn comparable(node: &Term) -> String {
    if let Term::Literal(literal) = node
        && let Ok(Object::Literal(value)) = Object::try_from(node.clone())
        && let Some(number) = value.numeric_value().and_then(|number| number.to_decimal())
    {
        return format!("{}^^{}", number.normalize(), literal.datatype());
    }
    node.to_string()
}

impl ManifestEntry for NodeExprTest {
    fn parse(manifest: &mut ManifestGraph, entry: NamedOrBlankNode) -> Result<Self, TestSuiteError> {
        let label = manifest
            .value(&entry, &RdfsVocab::rdfs_label().into())?
            .map(|label| label.to_string())
            .unwrap_or_else(|| entry.to_string());

        let action: NamedOrBlankNode = manifest
            .required_value(&entry, &TestManifestVocab::mf_action().into())?
            .try_into()?;

        let node_expr = manifest.required_value(&action, &ShaclTestVocab::sht_node_expr().into())?;
        let fnode = manifest.value(&action, &ShaclTestVocab::sht_focus_node().into())?;

        let ignore_order = manifest
            .value(&action, &ShaclTestVocab::sht_ignore_order().into())?
            .map(|t| t.to_string().contains("true"))
            .unwrap_or(false);

        let mut scope = HashMap::new();
        for triple in manifest.store().triples_matching(&action, &Any, &Any)? {
            let predicate = triple.pred().as_str().to_owned();
            if let Some(name) = predicate.strip_prefix(ShaclTestVocab::SHT_SCOPE_PREFIX) {
                scope.insert(name.to_owned(), triple.obj().clone());
            }
        }

        let expected = match manifest.value(&entry, &TestManifestVocab::mf_result().into())? {
            None => NodeExprResult::Nodes(Vec::new()),
            Some(res) if res == Term::NamedNode(ShaclTestVocab::sht_failure().into()) => NodeExprResult::Failure(None),
            Some(res) => NodeExprResult::Nodes(manifest.list(res)?),
        };

        Ok(Self {
            label,
            node_expr,
            fnode,
            scope,
            ignore_order,
            expected,
        })
    }
}

impl NodeExprManifest {
    /// Parses, compiles and evaluates test's node expressions. Only a failure of the evaluation
    /// itself is a result, not one to parse or compile the expression.
    pub fn evaluate(&self, test: &NodeExprTest) -> Result<NodeExprResult, TestSuiteError> {
        let store = self.graph().store();
        let mut parser = ShaclParser::new(store.clone());
        let ast = parser.parse()?;
        let expr: ASTNodeExpr = parser.parse_node_expr(&test.node_expr)?;
        let mut ir = IRSchema::compile(&ast)?;
        let expr: IRNodeExpr = IRNodeExpr::compile(&expr, &ast, &mut ir)?;

        let mut engine = NativeEngine::new(RecursionSemantics::default());
        let scope = Scope::Variables(test.scope.clone());

        Ok(
            match expr.evaluate(store, test.fnode.as_ref(), &scope, &mut engine, &ir) {
                Ok(nodes) => NodeExprResult::Nodes(nodes),
                Err(error) => NodeExprResult::Failure(Some(error.to_string())),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_by_their_value_and_datatype() {
        let node = |value: &str, datatype: &str| {
            comparable(
                &format!("\"{value}\"^^<http://www.w3.org/2001/XMLSchema#{datatype}>")
                    .parse()
                    .unwrap(),
            )
        };
        assert_eq!(node("4.0", "decimal"), node("4", "decimal"));
        assert_eq!(node("00", "decimal"), node("0", "decimal"));
        assert_ne!(node("4", "decimal"), node("5", "decimal"));
        assert_ne!(node("4", "decimal"), node("4", "integer"));
        assert_ne!(node("4", "string"), node("4.0", "string"));
    }
}
