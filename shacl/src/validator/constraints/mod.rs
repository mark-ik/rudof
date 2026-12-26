mod core;
mod sparql;
pub(crate) use core::Owners;
#[cfg(test)]
#[cfg(all(feature = "sparql", not(target_family = "wasm")))]
mod shacl12_test;
#[cfg(feature = "sparql")]
mod test;

use crate::error::ValidationError;
use crate::ir::components::{
    And, Datatype, Deactivated, Disjoint, Equals, Expression, HasValue, In, LanguageIn, LessThan, LessThanOrEquals,
    MaxCount, MaxListLength, MemberShape, MinCount, MinListLength, Node, NodeByExpression, Nodekind, Not, Or,
    QualifiedValueShape, ReifierShape, RootClass, SingleLine, SomeValue, SubsetOf, UniqueLang, UniqueMembers,
    UniqueValuesFor, Xone,
};
use crate::ir::{IRComponent, IRSchema, IRShape};
use crate::types::MessageMap;
use crate::validator::engine::{Engine, Validate};
use crate::validator::iteration::IterationStrategy;
#[cfg(feature = "sparql-constraints")]
use crate::validator::iteration::ValueNodeIteration;
use crate::validator::nodes::{FocusNodes, ValueNodes};
use crate::validator::report::{Evidence, ValidationOutcome, ValidationResult};
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::query::QueryRDF;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::{NeighsRDF, Rdf, SHACLPath};
use std::fmt::Debug;
use std::marker::PhantomData;
use std::sync::Arc;

// TODO - Move to crate::validator
pub trait Validator<RDF: NeighsRDF + Debug> {
    fn validate(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &RDF,
        engine: &mut dyn Engine<RDF>,
        value_nodes: &ValueNodes<RDF>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError>;
}
// TODO - Move to crate::validator
pub trait NativeValidator<RDF: NeighsRDF> {
    fn validate_native(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &RDF,
        engine: &mut dyn Engine<RDF>,
        value_nodes: &ValueNodes<RDF>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError>;
}
// TODO - Move to crate::validator
#[cfg(feature = "sparql-constraints")]
pub trait BasicSparqlValidator<RDF: QueryRDF + NeighsRDF + Debug> {
    fn validate_sparql(
        &self,
        component: &IRComponent,
        shape: &IRShape,
        store: &RDF,
        engine: &mut dyn Engine<RDF>,
        value_nodes: &ValueNodes<RDF>,
        source_shape: Option<&IRShape>,
        maybe_path: Option<&SHACLPath>,
        shapes_graph: &IRSchema,
    ) -> Result<ValidationOutcome, ValidationError>;
}

macro_rules! impl_validators_via_validate {
    ($ty:ty) => {
        impl<S> crate::validator::constraints::NativeValidator<S> for $ty
        where
            S: rudof_rdf::rdf_core::NeighsRDF + std::fmt::Debug + 'static,
        {
            fn validate_native(
                &self,
                component: &crate::ir::IRComponent,
                shape: &crate::ir::IRShape,
                store: &S,
                engine: &mut dyn crate::validator::engine::Engine<S>,
                value_nodes: &crate::validator::nodes::ValueNodes<S>,
                source_shape: Option<&crate::ir::IRShape>,
                maybe_path: Option<&rudof_rdf::rdf_core::SHACLPath>,
                shapes_graph: &crate::ir::IRSchema,
            ) -> Result<crate::validator::report::ValidationOutcome, crate::validator::error::ValidationError> {
                self.validate(
                    component,
                    shape,
                    store,
                    engine,
                    value_nodes,
                    source_shape,
                    maybe_path,
                    shapes_graph,
                )
            }
        }

        #[cfg(feature = "sparql-constraints")]
        impl<S> crate::validator::constraints::BasicSparqlValidator<S> for $ty
        where
            S: rudof_rdf::rdf_core::query::QueryRDF + rudof_rdf::rdf_core::NeighsRDF + std::fmt::Debug + 'static,
        {
            fn validate_sparql(
                &self,
                component: &crate::ir::IRComponent,
                shape: &crate::ir::IRShape,
                store: &S,
                engine: &mut dyn crate::validator::engine::Engine<S>,
                value_nodes: &crate::validator::nodes::ValueNodes<S>,
                source_shape: Option<&crate::ir::IRShape>,
                maybe_path: Option<&rudof_rdf::rdf_core::SHACLPath>,
                shapes_graph: &crate::ir::IRSchema,
            ) -> Result<crate::validator::report::ValidationOutcome, crate::validator::error::ValidationError> {
                self.validate(
                    component,
                    shape,
                    store,
                    engine,
                    value_nodes,
                    source_shape,
                    maybe_path,
                    shapes_graph,
                )
            }
        }
    };
}

// TODO - Maybe this can be replaced with blanket implementation
// TODO - If the remaining constraint are equal for native and sparql
impl_validators_via_validate!(MinCount);
impl_validators_via_validate!(MaxCount);
impl_validators_via_validate!(Or);
impl_validators_via_validate!(And);
impl_validators_via_validate!(Not);
impl_validators_via_validate!(Xone);
impl_validators_via_validate!(Deactivated);
impl_validators_via_validate!(In);
impl_validators_via_validate!(HasValue);
impl_validators_via_validate!(Node);
impl_validators_via_validate!(SomeValue);
impl_validators_via_validate!(ReifierShape);
impl_validators_via_validate!(RootClass);
impl_validators_via_validate!(UniqueValuesFor);
impl_validators_via_validate!(MemberShape);
impl_validators_via_validate!(MinListLength);
impl_validators_via_validate!(MaxListLength);
impl_validators_via_validate!(UniqueMembers);
impl_validators_via_validate!(QualifiedValueShape);
impl_validators_via_validate!(LanguageIn);
impl_validators_via_validate!(UniqueLang);
impl_validators_via_validate!(SingleLine);
impl_validators_via_validate!(Datatype);
impl_validators_via_validate!(Nodekind);
impl_validators_via_validate!(Equals);
impl_validators_via_validate!(Disjoint);
impl_validators_via_validate!(LessThan);
impl_validators_via_validate!(LessThanOrEquals);
impl_validators_via_validate!(SubsetOf);
impl_validators_via_validate!(Expression);
impl_validators_via_validate!(NodeByExpression);

// TODO - move to crate::shacl_component
pub(crate) struct ShaclComponent<'a, S> {
    component: &'a IRComponent,
    _marker: PhantomData<S>,
}

// TODO - move to crate::shacl_component
impl<'a, S> ShaclComponent<'a, S> {
    pub fn new(component: &'a IRComponent) -> Self {
        Self {
            component,
            _marker: PhantomData,
        }
    }

    pub fn component(&self) -> &'a IRComponent {
        self.component
    }
}

// TODO - Move to crate::deref
pub(crate) trait ValidatorDeref<'a, V: ?Sized + 'a> {
    fn deref(&self) -> &'a V;
}

impl<'a, S: NeighsRDF + Debug + 'static> ValidatorDeref<'a, dyn NativeValidator<S> + 'a> for ShaclComponent<'a, S> {
    fn deref(&self) -> &'a dyn NativeValidator<S> {
        match self.component() {
            IRComponent::Class(inner) => inner,
            IRComponent::Datatype(inner) => inner,
            IRComponent::NodeKind(inner) => inner,
            IRComponent::MinCount(inner) => inner,
            IRComponent::MaxCount(inner) => inner,
            IRComponent::MinExclusive(inner) => inner,
            IRComponent::MaxExclusive(inner) => inner,
            IRComponent::MinInclusive(inner) => inner,
            IRComponent::MaxInclusive(inner) => inner,
            IRComponent::MinLength(inner) => inner,
            IRComponent::MaxLength(inner) => inner,
            IRComponent::Pattern(inner) => inner,
            IRComponent::UniqueLang(inner) => inner,
            IRComponent::SingleLine(inner) => inner,
            IRComponent::MemberShape(inner) => inner,
            IRComponent::MinListLength(inner) => inner,
            IRComponent::MaxListLength(inner) => inner,
            IRComponent::UniqueMembers(inner) => inner,
            IRComponent::LanguageIn(inner) => inner,
            IRComponent::Equals(inner) => inner,
            IRComponent::Disjoint(inner) => inner,
            IRComponent::LessThan(inner) => inner,
            IRComponent::LessThanOrEquals(inner) => inner,
            IRComponent::SubsetOf(inner) => inner,
            IRComponent::Or(inner) => inner,
            IRComponent::And(inner) => inner,
            IRComponent::Not(inner) => inner,
            IRComponent::Xone(inner) => inner,
            IRComponent::Node(inner) => inner,
            IRComponent::SomeValue(inner) => inner,
            IRComponent::ReifierShape(inner) => inner,
            IRComponent::HasValue(inner) => inner,
            IRComponent::In(inner) => inner,
            IRComponent::RootClass(inner) => inner,
            IRComponent::UniqueValuesFor(inner) => inner,
            IRComponent::QualifiedValueShape(inner) => inner,
            IRComponent::Closed(inner) => inner,
            IRComponent::Deactivated(inner) => inner,
            IRComponent::Expression(inner) => inner,
            IRComponent::NodeByExpression(inner) => inner,
            IRComponent::BasicSparql(inner) => inner,
        }
    }
}

#[cfg(feature = "sparql-constraints")]
impl<'a, S: QueryRDF + NeighsRDF + Debug + 'static> ValidatorDeref<'a, dyn BasicSparqlValidator<S> + 'a>
    for ShaclComponent<'a, S>
{
    fn deref(&self) -> &'a dyn BasicSparqlValidator<S> {
        match self.component() {
            IRComponent::Class(inner) => inner,
            IRComponent::Datatype(inner) => inner,
            IRComponent::NodeKind(inner) => inner,
            IRComponent::MinCount(inner) => inner,
            IRComponent::MaxCount(inner) => inner,
            IRComponent::MinExclusive(inner) => inner,
            IRComponent::MaxExclusive(inner) => inner,
            IRComponent::MinInclusive(inner) => inner,
            IRComponent::MaxInclusive(inner) => inner,
            IRComponent::MinLength(inner) => inner,
            IRComponent::MaxLength(inner) => inner,
            IRComponent::Pattern(inner) => inner,
            IRComponent::UniqueLang(inner) => inner,
            IRComponent::SingleLine(inner) => inner,
            IRComponent::MemberShape(inner) => inner,
            IRComponent::MinListLength(inner) => inner,
            IRComponent::MaxListLength(inner) => inner,
            IRComponent::UniqueMembers(inner) => inner,
            IRComponent::LanguageIn(inner) => inner,
            IRComponent::Equals(inner) => inner,
            IRComponent::Disjoint(inner) => inner,
            IRComponent::LessThan(inner) => inner,
            IRComponent::LessThanOrEquals(inner) => inner,
            IRComponent::SubsetOf(inner) => inner,
            IRComponent::Or(inner) => inner,
            IRComponent::And(inner) => inner,
            IRComponent::Not(inner) => inner,
            IRComponent::Xone(inner) => inner,
            IRComponent::Node(inner) => inner,
            IRComponent::SomeValue(inner) => inner,
            IRComponent::ReifierShape(inner) => inner,
            IRComponent::HasValue(inner) => inner,
            IRComponent::In(inner) => inner,
            IRComponent::RootClass(inner) => inner,
            IRComponent::UniqueValuesFor(inner) => inner,
            IRComponent::QualifiedValueShape(inner) => inner,
            IRComponent::Closed(inner) => inner,
            IRComponent::Deactivated(inner) => inner,
            IRComponent::Expression(inner) => inner,
            IRComponent::NodeByExpression(inner) => inner,
            IRComponent::BasicSparql(inner) => inner,
        }
    }
}

/// Makes the results and evidences of one constraint of a shape.
struct Reporter<'a> {
    component: Arc<Object>,
    source: Arc<Object>,
    shape: &'a IRShape,
    path: Option<Arc<SHACLPath>>,
}

impl<'a> Reporter<'a> {
    fn new(component: &IRComponent, shape: &'a IRShape, path: Option<&SHACLPath>) -> Self {
        Self {
            component: Arc::new(Object::iri(component.into())),
            source: Arc::new(shape.id().clone()),
            shape,
            path: path.cloned().map(Arc::new),
        }
    }

    fn result(&self, focus: impl Into<Arc<Object>>, value: Option<Object>, message: String) -> ValidationResult {
        self.result_with(focus, value, shared_message(message))
    }

    fn result_with(
        &self,
        focus: impl Into<Arc<Object>>,
        value: Option<Object>,
        message: Arc<MessageMap>,
    ) -> ValidationResult {
        ValidationResult::new(focus, self.component.clone(), self.shape.severity().clone())
            .with_shared_source(Some(self.source.clone()))
            .with_message(message)
            .with_shared_path(self.path.clone())
            .with_value(value)
    }

    fn evidence(&self, focus: impl Into<Arc<Object>>, value: Option<Object>) -> Evidence {
        Evidence::new(focus, self.component.clone())
            .with_shared_source(Some(self.source.clone()))
            .with_shared_path(self.path.clone())
            .with_value(value)
    }
}

/// A message that any number of results can have.
fn shared_message(message: String) -> Arc<MessageMap> {
    Arc::new(MessageMap::from(message))
}

/// The results that keep `node` from conforming to `shape`, which `parent` refers to, or `None` if it conforms.
pub(crate) fn failed_checks<S: NeighsRDF + Debug>(
    node: &S::Term,
    shape: &IRShape,
    parent: &IRShape,
    store: &S,
    engine: &mut dyn Engine<S>,
    shapes_graph: &IRSchema,
) -> Result<Option<Vec<ValidationResult>>, ValidationError> {
    let node = FocusNodes::single(node.clone());
    let outcome = shape.validate(store, engine, Some(&node), Some(parent), shapes_graph)?;
    if engine.conforms(&outcome) {
        return Ok(None);
    }
    let (results, _) = outcome.into_parts();
    Ok(Some(
        results.into_iter().map(ValidationResult::without_details).collect(),
    ))
}

/// Adds a result to the outcome for each item that `violates` is true for, and an evidence for the others.
fn apply<S: Rdf, I: IterationStrategy<S>>(
    component: &IRComponent,
    shape: &IRShape,
    value_nodes: &ValueNodes<S>,
    strategy: I,
    violates: impl Fn(&S::Term, &I::Item) -> Result<bool, ValidationError>,
    msg: impl Fn(&I::Item) -> Arc<MessageMap>,
    maybe_path: Option<&SHACLPath>,
) -> Result<ValidationOutcome, ValidationError> {
    let report = Reporter::new(component, shape, maybe_path);
    let mut outcome = ValidationOutcome::new();
    let mut last: Option<(&S::Term, Arc<Object>)> = None;
    for (focus_node, item) in strategy.iterate(value_nodes) {
        value_nodes.check_limits(shape, &outcome)?;
        // The items of a focus node come one after the other
        let focus = match &last {
            Some((node, focus)) if std::ptr::eq(*node, focus_node) => focus.clone(),
            _ => {
                let focus = Arc::new(S::term_as_object(focus_node)?);
                last = Some((focus_node, focus.clone()));
                focus
            },
        };
        if violates(focus_node, item)? {
            outcome.push_violation(report.result_with(focus, strategy.to_object(item), msg(item)));
        } else if value_nodes.keeps_evidences() {
            outcome.push_evidence(report.evidence(focus, strategy.to_object(item)));
        }
    }
    Ok(outcome)
}

/// Validate with a boolean evaluator. If the evaluator returns true, it means there is a violation
fn validate_with<S: Rdf, I: IterationStrategy<S>>(
    component: &IRComponent,
    shape: &IRShape,
    value_nodes: &ValueNodes<S>,
    strategy: I,
    evaluator: impl Fn(&I::Item) -> bool,
    msg: &str,
    maybe_path: Option<&SHACLPath>,
) -> Result<ValidationOutcome, ValidationError> {
    let message = shared_message(msg.to_owned());
    apply(
        component,
        shape,
        value_nodes,
        strategy,
        |_, item| Ok(evaluator(item)),
        |_| message.clone(),
        maybe_path,
    )
}

/// Like [`validate_with`], with a message that depends on the item.
fn validate_with_message<S: Rdf, I: IterationStrategy<S>>(
    component: &IRComponent,
    shape: &IRShape,
    value_nodes: &ValueNodes<S>,
    strategy: I,
    evaluator: impl Fn(&I::Item) -> bool,
    msg: impl Fn(&I::Item) -> String,
    maybe_path: Option<&SHACLPath>,
) -> Result<ValidationOutcome, ValidationError> {
    apply(
        component,
        shape,
        value_nodes,
        strategy,
        |_, item| Ok(evaluator(item)),
        |item| shared_message(msg(item)),
        maybe_path,
    )
}

/// Runs an ASK query per value node and emits a violation when the query
/// returns `false`, or when the closure returns `None` for a value node: one
/// that can't be rendered into a SPARQL query, such as a triple term, has
/// neither a string nor an order.
#[cfg(feature = "sparql-constraints")]
fn validate_ask_with_opt<S: QueryRDF>(
    component: &IRComponent,
    shape: &IRShape,
    store: &S,
    value_nodes: &ValueNodes<S>,
    eval_query: impl Fn(&S::Term) -> Option<String>,
    msg: &str,
    maybe_path: Option<&SHACLPath>,
) -> Result<ValidationOutcome, ValidationError> {
    let message = shared_message(msg.to_owned());
    apply(
        component,
        shape,
        value_nodes,
        ValueNodeIteration,
        |_, vn| match eval_query(vn) {
            None => Ok(true),
            Some(query) => match store.query_ask(&query) {
                Ok(ask) => Ok(!ask),
                Err(err) => Err(ValidationError::ask_query_error::<S>(err)),
            },
        },
        |_| message.clone(),
        maybe_path,
    )
}

/// Format an [`Object`] as SPARQL term syntax.
/// Returns `None` for blank nodes, which can't be
/// referenced by label in a SPARQL query — bare `_:foo`
/// text is treated by the SPARQL engine as a fresh
/// existential variable, not a reference to the concrete
/// blank node in the data graph.
#[cfg(feature = "sparql-constraints")]
pub(crate) fn object_as_sparql(object: &Object) -> Option<String> {
    match object {
        Object::Iri(iri) => Some(format!("<{}>", iri.as_str())),
        Object::BlankNode(_) | Object::Triple { .. } => None,
        Object::Literal(lit) => {
            let lex = escape_sparql_string(lit.lexical_form());
            if let Some(lang) = lit.lang() {
                Some(format!("\"{lex}\"@{lang}"))
            } else {
                let dt = lit.datatype();
                let dt_iri = dt.get_iri().ok()?;
                Some(format!("\"{lex}\"^^<{}>", dt_iri.as_str()))
            }
        },
    }
}

/// Formats a Term as SPARQL term syntax.
#[cfg(feature = "sparql-constraints")]
pub(crate) fn term_as_sparql<S: Rdf>(term: &S::Term) -> Option<String> {
    let obj = S::term_as_object(term).ok()?;
    object_as_sparql(&obj)
}

/// Escape a string for inclusion in a SPARQL double-quoted literal.
#[cfg(feature = "sparql-constraints")]
fn escape_sparql_string(s: impl AsRef<str>) -> String {
    let mut out = String::with_capacity(s.as_ref().len());
    for ch in s.as_ref().chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}
