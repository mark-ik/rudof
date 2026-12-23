use crate::ast::node_expr::ASTNodeExpr;
use crate::ir::components::SparqlInvocation;
use crate::types::{ClosedValue, MessageMap, NodeKind, Value};
use prefixmap::{IriRef, PrefixMap};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::SHACLPath;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::{ConcreteLiteral, Lang};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use std::collections::HashSet;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ASTComponent {
    /// The classes of which a value node has one.
    Class(Vec<IriS>),
    /// The datatypes of which a value node has one.
    Datatype(Vec<IriRef>),
    /// The node kinds of which a value node has one.
    NodeKind(Vec<NodeKind>),
    MinCount(isize),
    MaxCount(isize),
    MinExclusive(ConcreteLiteral),
    MaxExclusive(ConcreteLiteral),
    MinInclusive(ConcreteLiteral),
    MaxInclusive(ConcreteLiteral),
    MinLength(isize),
    MaxLength(isize),
    Pattern {
        pattern: String,
        flags: Option<String>,
    },
    UniqueLang(bool),
    SingleLine(bool),
    LanguageIn(Vec<Lang>),
    MemberShape(Object),
    MinListLength(usize),
    MaxListLength(usize),
    UniqueMembers(bool),
    Equals(SHACLPath),
    Disjoint(SHACLPath),
    LessThan(SHACLPath),
    LessThanOrEquals(SHACLPath),
    SubsetOf(SHACLPath),
    Or(Vec<Object>),
    And(Vec<Object>),
    Not(Object),
    Xone(Vec<Object>),
    Closed {
        closed: ClosedValue,
        ignored_properties: HashSet<IriS>,
    },
    Node(Object),
    SomeValue(Object),
    ReifierShape {
        shape: Object,
        reification_required: bool,
    },
    HasValue(Value),
    In(Vec<Value>),
    /// The classes of which a value node is one, or a subclass of one.
    RootClass(Vec<IriS>),
    /// The properties that no two target nodes have the same values for.
    UniqueValuesFor(Vec<IriS>),
    QualifiedValueShape {
        shape: Object,
        q_min_count: Option<isize>,
        q_max_count: Option<isize>,
        disjoint: Option<bool>,
        siblings: Vec<Object>,
    },
    Deactivated(ASTNodeExpr),
    Expression {
        expr: ASTNodeExpr,
        source: Object,
    },
    NodeByExpression(ASTNodeExpr),
    BasicSparql {
        source: Object,
        select: String,
        message: Option<MessageMap>,
        deactivated: Option<bool>,
        prefixes: Option<PrefixMap>,
    },
    CustomSparql {
        invocation: SparqlInvocation,
        query: String,
        message: Option<MessageMap>,
        prefixes: Option<PrefixMap>,
    },
}

fn joined(values: impl IntoIterator<Item = impl Display>) -> String {
    values
        .into_iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Display for ASTComponent {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ASTComponent::Class(classes) => write!(f, "class({})", joined(classes)),
            ASTComponent::Datatype(datatypes) => write!(f, "datatype({})", joined(datatypes)),
            ASTComponent::NodeKind(node_kinds) => write!(f, "nodeKind({})", joined(node_kinds)),
            ASTComponent::MinCount(qty) => write!(f, "minCount({qty})"),
            ASTComponent::MaxCount(qty) => write!(f, "maxCount({qty})"),
            ASTComponent::MinExclusive(lit) => write!(f, "minExclusive({lit})"),
            ASTComponent::MaxExclusive(lit) => write!(f, "maxExclusive({lit})"),
            ASTComponent::MinInclusive(lit) => write!(f, "minInclusive({lit})"),
            ASTComponent::MaxInclusive(lit) => write!(f, "maxInclusive({lit})"),
            ASTComponent::MinLength(l) => write!(f, "minLength({l})"),
            ASTComponent::MaxLength(l) => write!(f, "maxLength({l})"),
            ASTComponent::Pattern { pattern, flags } => match flags {
                None => write!(f, "pattern({pattern})"),
                Some(flags) => write!(f, "pattern({pattern}, {flags})"),
            },
            ASTComponent::UniqueLang(l) => write!(f, "uniqueLang({l})"),
            ASTComponent::SingleLine(b) => write!(f, "singleLine({b})"),
            ASTComponent::LanguageIn(l) => {
                let str = joined(l);
                write!(f, "languageIn[{str}]")
            },
            ASTComponent::MemberShape(obj) => write!(f, "memberShape({obj})"),
            ASTComponent::MinListLength(l) => write!(f, "minListLength({l})"),
            ASTComponent::MaxListLength(l) => write!(f, "maxListLength({l})"),
            ASTComponent::UniqueMembers(b) => write!(f, "uniqueMembers({b})"),
            ASTComponent::Equals(path) => write!(f, "equals({path})"),
            ASTComponent::Disjoint(path) => write!(f, "disjoint({path})"),
            ASTComponent::LessThan(path) => write!(f, "lessThan({path})"),
            ASTComponent::LessThanOrEquals(path) => write!(f, "lessThanOrEquals({path})"),
            ASTComponent::SubsetOf(path) => write!(f, "subsetOf({path})"),
            ASTComponent::Or(obj) => {
                let str = joined(obj);
                write!(f, "or[{str}]")
            },
            ASTComponent::And(obj) => {
                let str = joined(obj);
                write!(f, "and[{str}]")
            },
            ASTComponent::Not(obj) => write!(f, "not({obj})"),
            ASTComponent::Xone(obj) => {
                let str = joined(obj);
                write!(f, "xone[{str}]")
            },
            ASTComponent::Closed {
                closed,
                ignored_properties,
            } => write!(
                f,
                "closed({closed}{})",
                if ignored_properties.is_empty() {
                    "".to_owned()
                } else {
                    format!(", Ignored props: [{}]", joined(ignored_properties))
                }
            ),
            ASTComponent::Node(obj) => write!(f, "node({obj})"),
            ASTComponent::SomeValue(obj) => write!(f, "someValue({obj})"),
            ASTComponent::ReifierShape {
                shape,
                reification_required,
            } => write!(f, "reifierShape({shape}, required: {reification_required})"),
            ASTComponent::HasValue(v) => write!(f, "hasValue({v})"),
            ASTComponent::In(v) => {
                let str = joined(v);
                write!(f, "in[{str}]")
            },
            ASTComponent::RootClass(classes) => write!(f, "rootClass({})", joined(classes)),
            ASTComponent::UniqueValuesFor(properties) => write!(f, "uniqueValuesFor({})", joined(properties)),
            ASTComponent::QualifiedValueShape {
                shape,
                disjoint,
                siblings,
                q_max_count,
                q_min_count,
            } => {
                write!(
                    f,
                    "qualifiedValueShape(shape: {shape}, qualified_min_count: {q_min_count:?}, qualified_max_count: {q_max_count:?}, qualified_value_shape_disjoint: {disjoint:?}{}",
                    if siblings.is_empty() {
                        "".to_owned()
                    } else {
                        format!(", siblings: [{}]", joined(siblings))
                    }
                )
            },
            ASTComponent::Deactivated(b) => write!(f, "deactivated({b})"),
            ASTComponent::CustomSparql { invocation, query, .. } => {
                write!(f, "custom SPARQL component {}: {query}", invocation.component)
            },
            ASTComponent::Expression { expr, .. } => write!(f, "expression({expr})"),
            ASTComponent::NodeByExpression(e) => write!(f, "nodeByExpression({e})"),
            ASTComponent::BasicSparql {
                prefixes,
                message,
                deactivated,
                select,
                ..
            } => write!(
                f,
                "basic_sparql: (select: {select}{}{}{})",
                if let Some(deactivated) = deactivated {
                    format!(", deactivated: {deactivated}")
                } else {
                    "".to_owned()
                },
                if let Some(msg) = message {
                    format!(", message: {msg}")
                } else {
                    "".to_owned()
                },
                if let Some(prefixes) = prefixes {
                    format!(", prefixes: {prefixes}")
                } else {
                    "".to_owned()
                }
            ),
        }
    }
}

impl From<ASTComponent> for IriS {
    fn from(value: ASTComponent) -> Self {
        match value {
            ASTComponent::Class(_) => ShaclVocab::sh_class(),
            ASTComponent::Datatype(_) => ShaclVocab::sh_datatype(),
            ASTComponent::NodeKind(_) => ShaclVocab::sh_node_kind(),
            ASTComponent::MinCount(_) => ShaclVocab::sh_min_count(),
            ASTComponent::MaxCount(_) => ShaclVocab::sh_max_count(),
            ASTComponent::MinExclusive(_) => ShaclVocab::sh_min_exclusive(),
            ASTComponent::MaxExclusive(_) => ShaclVocab::sh_max_exclusive(),
            ASTComponent::MinInclusive(_) => ShaclVocab::sh_min_inclusive(),
            ASTComponent::MaxInclusive(_) => ShaclVocab::sh_max_inclusive(),
            ASTComponent::MinLength(_) => ShaclVocab::sh_min_length(),
            ASTComponent::MaxLength(_) => ShaclVocab::sh_max_length(),
            ASTComponent::Pattern { .. } => ShaclVocab::sh_pattern(),
            ASTComponent::UniqueLang(_) => ShaclVocab::sh_unique_lang(),
            ASTComponent::SingleLine(_) => ShaclVocab::sh_single_line(),
            ASTComponent::LanguageIn(_) => ShaclVocab::sh_language_in(),
            ASTComponent::MemberShape(_) => ShaclVocab::sh_member_shape(),
            ASTComponent::MinListLength(_) => ShaclVocab::sh_min_list_length(),
            ASTComponent::MaxListLength(_) => ShaclVocab::sh_max_list_length(),
            ASTComponent::UniqueMembers(_) => ShaclVocab::sh_unique_members(),
            ASTComponent::Equals(_) => ShaclVocab::sh_equals(),
            ASTComponent::Disjoint(_) => ShaclVocab::sh_disjoint(),
            ASTComponent::LessThan(_) => ShaclVocab::sh_less_than(),
            ASTComponent::LessThanOrEquals(_) => ShaclVocab::sh_less_than_or_equals(),
            ASTComponent::SubsetOf(_) => ShaclVocab::sh_subset_of(),
            ASTComponent::Or(_) => ShaclVocab::sh_or(),
            ASTComponent::And(_) => ShaclVocab::sh_and(),
            ASTComponent::Not(_) => ShaclVocab::sh_not(),
            ASTComponent::Xone(_) => ShaclVocab::sh_xone(),
            ASTComponent::Closed { .. } => ShaclVocab::sh_closed(),
            ASTComponent::Node(_) => ShaclVocab::sh_node(),
            ASTComponent::SomeValue(_) => ShaclVocab::sh_some_value(),
            ASTComponent::ReifierShape { .. } => ShaclVocab::sh_reifier_shape(),
            ASTComponent::HasValue(_) => ShaclVocab::sh_has_value(),
            ASTComponent::In(_) => ShaclVocab::sh_in(),
            ASTComponent::RootClass(_) => ShaclVocab::sh_root_class(),
            ASTComponent::UniqueValuesFor(_) => ShaclVocab::sh_unique_values_for(),
            ASTComponent::QualifiedValueShape { .. } => ShaclVocab::sh_qualified_value_shape(),
            ASTComponent::Deactivated(_) => ShaclVocab::sh_deactivated(),
            ASTComponent::Expression { .. } => ShaclVocab::sh_expression(),
            ASTComponent::NodeByExpression(_) => ShaclVocab::sh_node_by_expression(),
            ASTComponent::BasicSparql { .. } => ShaclVocab::sh_sparql(),
            ASTComponent::CustomSparql { invocation, .. } => invocation.component,
        }
    }
}
