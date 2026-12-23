use crate::ast::{ASTComponent, ASTSchema};
use crate::ir::components::{
    And, BasicSparql, Class, Closed, Datatype, Deactivated, Disjoint, Equals, Expression, HasValue, In, LanguageIn,
    LessThan, LessThanOrEquals, MaxCount, MaxExclusive, MaxInclusive, MaxLength, MaxListLength, MemberShape, MinCount,
    MinExclusive, MinInclusive, MinLength, MinListLength, Node, NodeByExpression, Nodekind, Not, Or, Pattern,
    QualifiedValueShape, ReifierShape, RootClass, SingleLine, SomeValue, SubsetOf, UniqueLang, UniqueMembers,
    UniqueValuesFor, Xone,
};
use crate::ir::dg::{DependencyGraph, PosNeg};
use crate::ir::error::IRError;
use crate::ir::node_expr::IRNodeExpr;
use crate::ir::schema::IRSchema;
use crate::ir::shape::IRShape;
use crate::ir::shape_label_idx::ShapeLabelIdx;
use crate::ir::{convert_iri_ref, convert_value};
use crate::types::{ClosedValue, NodeKind};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::ConcreteLiteral;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{BuildRDF, SHACLPath};
use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone)]
pub enum IRComponent {
    Class(Class),
    Datatype(Datatype),
    NodeKind(Nodekind),
    MinCount(MinCount),
    MaxCount(MaxCount),
    MinExclusive(MinExclusive),
    MaxExclusive(MaxExclusive),
    MinInclusive(MinInclusive),
    MaxInclusive(MaxInclusive),
    MinLength(MinLength),
    MaxLength(MaxLength),
    Pattern(Pattern),
    UniqueLang(UniqueLang),
    SingleLine(SingleLine),
    LanguageIn(LanguageIn),
    MemberShape(MemberShape),
    MinListLength(MinListLength),
    MaxListLength(MaxListLength),
    UniqueMembers(UniqueMembers),
    Equals(Equals),
    Disjoint(Disjoint),
    LessThan(LessThan),
    LessThanOrEquals(LessThanOrEquals),
    SubsetOf(SubsetOf),
    Or(Or),
    And(And),
    Not(Not),
    Xone(Xone),
    Node(Node),
    SomeValue(SomeValue),
    ReifierShape(ReifierShape),
    HasValue(HasValue),
    In(In),
    RootClass(RootClass),
    UniqueValuesFor(UniqueValuesFor),
    QualifiedValueShape(QualifiedValueShape),
    Closed(Closed),
    Deactivated(Deactivated),
    Expression(Expression),
    NodeByExpression(NodeByExpression),
    BasicSparql(BasicSparql),
}

impl IRComponent {
    /// Compiles an AST SHACL component to an IR SHACL Component
    /// It returns None for components that are not represented in the IR,
    /// such as sh:closed and sh:deactivated.
    /// It returns a vector of (PosNeg, ShapeLabelIdx) pairs for components that are represented in the IR.
    /// The vector is list of dependant shapes for cases with recursion
    // TODO - Update comment to match current behaviour
    pub fn compile(component: &ASTComponent, ast: &ASTSchema, ir: &mut IRSchema) -> Result<Self, IRError> {
        let result = match component.clone() {
            ASTComponent::Class(classes) => IRComponent::Class(Class::new(classes)),
            ASTComponent::Datatype(iris) => {
                let datatypes = iris.into_iter().map(convert_iri_ref).collect::<Result<_, _>>()?;
                IRComponent::Datatype(Datatype::new(datatypes))
            },
            ASTComponent::NodeKind(node_kinds) => IRComponent::NodeKind(Nodekind::new(node_kinds)),
            ASTComponent::MinCount(n) => IRComponent::MinCount(MinCount::new(n)),
            ASTComponent::MaxCount(n) => IRComponent::MaxCount(MaxCount::new(n)),
            ASTComponent::MinExclusive(lit) => IRComponent::MinExclusive(MinExclusive::new(lit)),
            ASTComponent::MaxExclusive(lit) => IRComponent::MaxExclusive(MaxExclusive::new(lit)),
            ASTComponent::MinInclusive(lit) => IRComponent::MinInclusive(MinInclusive::new(lit)),
            ASTComponent::MaxInclusive(lit) => IRComponent::MaxInclusive(MaxInclusive::new(lit)),
            ASTComponent::MinLength(l) => IRComponent::MinLength(MinLength::new(l)),
            ASTComponent::MaxLength(l) => IRComponent::MaxLength(MaxLength::new(l)),
            ASTComponent::Pattern { pattern, flags } => {
                let pattern = Pattern::new(pattern, flags)?;
                IRComponent::Pattern(pattern)
            },
            ASTComponent::UniqueLang(lang) => IRComponent::UniqueLang(UniqueLang::new(lang)),
            ASTComponent::SingleLine(b) => IRComponent::SingleLine(SingleLine::new(b)),
            ASTComponent::LanguageIn(langs) => IRComponent::LanguageIn(LanguageIn::new(langs)),
            ASTComponent::MemberShape(obj) => {
                let idx = ir.register_shape(&obj, None, ast)?;
                IRComponent::MemberShape(MemberShape::new(idx))
            },
            ASTComponent::MinListLength(l) => IRComponent::MinListLength(MinListLength::new(l)),
            ASTComponent::MaxListLength(l) => IRComponent::MaxListLength(MaxListLength::new(l)),
            ASTComponent::UniqueMembers(b) => IRComponent::UniqueMembers(UniqueMembers::new(b)),
            ASTComponent::Equals(path) => IRComponent::Equals(Equals::new(path)),
            ASTComponent::Disjoint(path) => IRComponent::Disjoint(Disjoint::new(path)),
            ASTComponent::LessThan(path) => IRComponent::LessThan(LessThan::new(path)),
            ASTComponent::LessThanOrEquals(path) => IRComponent::LessThanOrEquals(LessThanOrEquals::new(path)),
            ASTComponent::SubsetOf(path) => IRComponent::SubsetOf(SubsetOf::new(path)),
            ASTComponent::Or(objs) => {
                let idxs = ir.register_shapes(objs, ast)?;
                IRComponent::Or(Or::new(idxs))
            },
            ASTComponent::And(objs) => {
                let idxs = ir.register_shapes(objs, ast)?;
                IRComponent::And(And::new(idxs))
            },
            ASTComponent::Not(obj) => {
                let idx = ir.register_shape(&obj, None, ast)?;
                IRComponent::Not(Not::new(idx))
            },
            ASTComponent::Xone(objs) => {
                let idxs = ir.register_shapes(objs, ast)?;
                IRComponent::Xone(Xone::new(idxs))
            },
            ASTComponent::Closed {
                closed,
                ignored_properties,
            } => IRComponent::Closed(Closed::new(closed, ignored_properties.into_iter().collect())),
            ASTComponent::Node(obj) => {
                let idx = ir.register_shape(&obj, None, ast)?;
                IRComponent::Node(Node::new(idx))
            },
            ASTComponent::SomeValue(obj) => {
                let idx = ir.register_shape(&obj, None, ast)?;
                IRComponent::SomeValue(SomeValue::new(idx))
            },
            ASTComponent::ReifierShape {
                shape,
                reification_required,
            } => {
                let idx = ir.register_shape(&shape, None, ast)?;
                IRComponent::ReifierShape(ReifierShape::new(idx, reification_required))
            },
            ASTComponent::HasValue(val) => {
                let term = convert_value(val)?;
                IRComponent::HasValue(HasValue::new(term))
            },
            ASTComponent::In(vals) => {
                let terms = vals.into_iter().map(convert_value).collect::<Result<Vec<_>, _>>()?;
                IRComponent::In(In::new(terms))
            },
            ASTComponent::RootClass(classes) => IRComponent::RootClass(RootClass::new(classes)),
            ASTComponent::UniqueValuesFor(properties) => IRComponent::UniqueValuesFor(UniqueValuesFor::new(properties)),
            ASTComponent::QualifiedValueShape {
                shape,
                q_min_count,
                q_max_count,
                disjoint,
                siblings,
            } => {
                let idx = ir.register_shape(&shape, None, ast)?;
                let compiled_siblings = ir.register_shapes(siblings, ast)?;

                IRComponent::QualifiedValueShape(QualifiedValueShape::new(
                    idx,
                    q_min_count,
                    q_max_count,
                    disjoint,
                    compiled_siblings,
                ))
            },
            ASTComponent::Deactivated(d) => {
                let d = IRNodeExpr::compile(&d, ast, ir)?;
                IRComponent::Deactivated(Deactivated::new(d))
            },
            ASTComponent::Expression { expr, source } => {
                let expr = IRNodeExpr::compile(&expr, ast, ir)?;
                IRComponent::Expression(Expression::new(expr, source))
            },
            ASTComponent::NodeByExpression(expr) => {
                let expr = IRNodeExpr::compile(&expr, ast, ir)?;
                IRComponent::NodeByExpression(NodeByExpression::new(expr))
            },
            ASTComponent::BasicSparql {
                source,
                select,
                deactivated,
                prefixes,
                message,
            } => {
                #[cfg(feature = "sparql-constraints")]
                check_prebinding(&select, prefixes.as_ref())?;
                IRComponent::BasicSparql(
                    BasicSparql::new(select)
                        .with_source(source)
                        .with_deactivated(deactivated)
                        .with_prefixes(prefixes)
                        .with_message(message),
                )
            },
            ASTComponent::CustomSparql {
                invocation,
                query,
                message,
                prefixes,
            } => IRComponent::BasicSparql(
                BasicSparql::new(query)
                    .with_invocation(invocation)
                    .with_message(message)
                    .with_prefixes(prefixes),
            ),
        };

        Ok(result)
    }
}

impl IRComponent {
    pub fn register<RDF: BuildRDF>(
        &self,
        id: &Object,
        graph: &mut RDF,
        shape_map: &HashMap<ShapeLabelIdx, IRShape>,
    ) -> Result<(), IRError> {
        match self {
            IRComponent::Class(c) => register_iris(c.classes(), ShaclVocab::sh_class(), id, graph),
            IRComponent::Datatype(d) => register_iris(d.datatypes(), ShaclVocab::sh_datatype(), id, graph),
            IRComponent::NodeKind(nk) => {
                let iris = nk.node_kinds().iter().map(|node_kind| match node_kind {
                    NodeKind::Iri => ShaclVocab::sh_iri(),
                    NodeKind::Lit => ShaclVocab::sh_literal(),
                    NodeKind::BNode => ShaclVocab::sh_blank_node(),
                    NodeKind::BNodeOrIri => ShaclVocab::sh_blank_node_or_iri(),
                    NodeKind::BNodeOrLit => ShaclVocab::sh_blank_node_or_literal(),
                    NodeKind::IriOrLit => ShaclVocab::sh_iri_or_literal(),
                    NodeKind::TripleTerm => ShaclVocab::sh_triple_term(),
                });
                register_iris(&iris.collect::<Vec<_>>(), ShaclVocab::sh_node_kind(), id, graph)
            },
            IRComponent::MinCount(mc) => {
                register_integer(mc.min_count() as isize, ShaclVocab::sh_min_count(), id, graph)
            },
            IRComponent::MaxCount(mc) => {
                register_integer(mc.max_count() as isize, ShaclVocab::sh_max_count(), id, graph)
            },
            IRComponent::MinExclusive(me) => {
                register_literal(me.min_exclusive(), ShaclVocab::sh_min_exclusive(), id, graph)
            },
            IRComponent::MaxExclusive(me) => {
                register_literal(me.max_exclusive(), ShaclVocab::sh_max_exclusive(), id, graph)
            },
            IRComponent::MinInclusive(mi) => {
                register_literal(mi.min_inclusive(), ShaclVocab::sh_min_inclusive(), id, graph)
            },
            IRComponent::MaxInclusive(mi) => {
                register_literal(mi.max_inclusive(), ShaclVocab::sh_max_inclusive(), id, graph)
            },
            IRComponent::MinLength(ml) => register_integer(ml.min_length(), ShaclVocab::sh_min_length(), id, graph),
            IRComponent::MaxLength(ml) => register_integer(ml.max_length(), ShaclVocab::sh_max_length(), id, graph),
            IRComponent::Pattern(p) => {
                if let Some(flags) = p.flags() {
                    register_literal(&ConcreteLiteral::str(flags), ShaclVocab::sh_flags(), id, graph)?;
                }
                register_literal(&ConcreteLiteral::str(p.pattern()), ShaclVocab::sh_pattern(), id, graph)
            },
            IRComponent::UniqueLang(ul) => register_boolean(ul.unique_lang(), ShaclVocab::sh_unique_lang(), id, graph),
            IRComponent::SingleLine(sl) => register_boolean(sl.single_line(), ShaclVocab::sh_single_line(), id, graph),
            IRComponent::LanguageIn(li) => {
                let langs = li.langs().iter().map(|l| ConcreteLiteral::str(&l.to_string()));
                register_list(langs.map(Object::Literal), ShaclVocab::sh_language_in(), id, graph)
            },
            IRComponent::MemberShape(ms) => {
                register_shape(ms.shape(), ShaclVocab::sh_member_shape(), id, graph, shape_map)
            },
            IRComponent::MinListLength(ml) => register_integer(
                ml.min_list_length() as isize,
                ShaclVocab::sh_min_list_length(),
                id,
                graph,
            ),
            IRComponent::MaxListLength(ml) => register_integer(
                ml.max_list_length() as isize,
                ShaclVocab::sh_max_list_length(),
                id,
                graph,
            ),
            IRComponent::UniqueMembers(um) => {
                register_boolean(um.unique_members(), ShaclVocab::sh_unique_members(), id, graph)
            },
            IRComponent::Equals(eq) => register_path(eq.path(), ShaclVocab::sh_equals(), id, graph),
            IRComponent::Disjoint(d) => register_path(d.path(), ShaclVocab::sh_disjoint(), id, graph),
            IRComponent::LessThan(lt) => register_path(lt.path(), ShaclVocab::sh_less_than(), id, graph),
            IRComponent::LessThanOrEquals(lte) => {
                register_path(lte.path(), ShaclVocab::sh_less_than_or_equals(), id, graph)
            },
            IRComponent::SubsetOf(s) => register_path(s.path(), ShaclVocab::sh_subset_of(), id, graph),
            IRComponent::Or(or) => register_shapes(or.shapes(), ShaclVocab::sh_or(), id, graph, shape_map),
            IRComponent::And(and) => register_shapes(and.shapes(), ShaclVocab::sh_and(), id, graph, shape_map),
            IRComponent::Not(not) => register_shape(not.shape(), ShaclVocab::sh_not(), id, graph, shape_map),
            IRComponent::Xone(xone) => register_shapes(xone.shapes(), ShaclVocab::sh_xone(), id, graph, shape_map),
            IRComponent::Node(n) => register_shape(n.shape(), ShaclVocab::sh_node(), id, graph, shape_map),
            IRComponent::SomeValue(sv) => register_shape(sv.shape(), ShaclVocab::sh_some_value(), id, graph, shape_map),
            IRComponent::ReifierShape(rs) => {
                register_shape(rs.shape(), ShaclVocab::sh_reifier_shape(), id, graph, shape_map)?;
                if !rs.reification_required() {
                    return Ok(());
                }
                register_boolean(true, ShaclVocab::sh_reification_required(), id, graph)
            },
            IRComponent::HasValue(hv) => match hv.value() {
                Object::Iri(iri) => register_iri(iri, ShaclVocab::sh_has_value(), id, graph),
                Object::Literal(lit) => register_literal(lit, ShaclVocab::sh_has_value(), id, graph),
                _ => unreachable!(),
            },
            IRComponent::In(i) => register_list(i.values().iter().cloned(), ShaclVocab::sh_in(), id, graph),
            IRComponent::RootClass(rc) => register_iris(rc.classes(), ShaclVocab::sh_root_class(), id, graph),
            IRComponent::UniqueValuesFor(uv) => {
                register_iris(uv.properties(), ShaclVocab::sh_unique_values_for(), id, graph)
            },
            IRComponent::QualifiedValueShape(qvs) => {
                if let Some(value) = qvs.qualified_min_count() {
                    register_integer(value, ShaclVocab::sh_qualified_min_count(), id, graph)?;
                }

                if let Some(value) = qvs.qualified_max_count() {
                    register_integer(value, ShaclVocab::sh_qualified_max_count(), id, graph)?;
                }

                if let Some(value) = qvs.qualified_value_shapes_disjoint() {
                    register_boolean(value, ShaclVocab::sh_qualified_value_shapes_disjoint(), id, graph)?;
                }

                register_shape(
                    qvs.shape(),
                    ShaclVocab::sh_qualified_value_shape(),
                    id,
                    graph,
                    shape_map,
                )
            },
            IRComponent::Closed(closed) => {
                match closed.closed() {
                    ClosedValue::ByTypes => {
                        register_iri(&ShaclVocab::sh_by_types(), ShaclVocab::sh_closed(), id, graph)?
                    },
                    value => register_boolean(value.is_closed(), ShaclVocab::sh_closed(), id, graph)?,
                }

                if closed.ignored_properties().is_empty() {
                    return Ok(());
                }
                let ignored = closed.ignored_properties().iter().cloned().map(Object::Iri);
                register_list(ignored, ShaclVocab::sh_ignored_properties(), id, graph)
            },
            IRComponent::Deactivated(deactivated) => {
                let value = deactivated.is_deactivated().register(graph, shape_map)?;
                register_term(&value, ShaclVocab::sh_deactivated(), id, graph)
            },
            IRComponent::Expression(expression) => {
                let value = expression.expr().register(graph, shape_map)?;
                register_term(&value, ShaclVocab::sh_expression(), id, graph)
            },
            IRComponent::NodeByExpression(nbe) => {
                let value = nbe.expr().register(graph, shape_map)?;
                register_term(&value, ShaclVocab::sh_node_by_expression(), id, graph)
            },
            IRComponent::BasicSparql(sparql) => {
                if let Some(invocation) = sparql.invocation() {
                    return invocation.parameters.values().try_for_each(|(path, value)| {
                        if let Some(value) = value {
                            register_term(&value.clone().into(), path.clone(), id, graph)?;
                        }
                        Ok(())
                    });
                }
                // Create a blank node to hold the constraint properties
                let bn_term: RDF::Term = if let Some(source) = sparql.source() {
                    source.clone().into()
                } else {
                    let bn = graph
                        .add_bnode()
                        .map_err(|e| IRError::from_rdf_err::<RDF>("add_bnode for sh:sparql", e))?;
                    let subject: RDF::Subject = bn.into();
                    subject.into()
                };
                let bn_obj = RDF::term_as_object(&bn_term)?;

                // Register bnode stuff
                register_literal(
                    &ConcreteLiteral::str(sparql.select()),
                    ShaclVocab::sh_select(),
                    &bn_obj,
                    graph,
                )?;

                if let Some(message) = sparql.message() {
                    message
                        .iter_literals()
                        .try_for_each(|lit| register_literal(&lit, ShaclVocab::sh_message(), &bn_obj, graph))?;
                }

                if let Some(deactivated) = sparql.deactivated() {
                    register_boolean(deactivated, ShaclVocab::sh_deactivated(), &bn_obj, graph)?;
                }

                if let Some(prefixes) = sparql.prefixes() {
                    prefixes
                        .iter()
                        .try_for_each(|(_, iri)| register_iri(iri, ShaclVocab::sh_prefixes(), &bn_obj, graph))?;
                }

                // Register sh:sparql bnode
                register_term(&bn_term, ShaclVocab::sh_sparql(), id, graph)
            },
        }
    }
}

impl IRComponent {
    pub fn add_edges(
        &self,
        idx: ShapeLabelIdx,
        dg: &mut DependencyGraph,
        posneg: PosNeg,
        ir: &IRSchema,
        cache: &mut HashSet<ShapeLabelIdx>,
    ) {
        match self {
            IRComponent::Or(or) => {
                for shape_idx in or.shapes() {
                    if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
                        dg.add_edge(idx, *shape_idx, posneg);
                        if cache.contains(shape_idx) {
                            continue;
                        }
                        cache.insert(*shape_idx);
                        shape.add_edges(*shape_idx, dg, posneg, ir, cache);
                    }
                }
            },
            IRComponent::And(and) => {
                for shape_idx in and.shapes() {
                    if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
                        dg.add_edge(idx, *shape_idx, posneg);
                        if cache.contains(shape_idx) {
                            continue;
                        }
                        cache.insert(*shape_idx);
                        shape.add_edges(*shape_idx, dg, posneg, ir, cache);
                    }
                }
            },
            IRComponent::Not(not) => {
                let shape_idx = not.shape();
                if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
                    // A shape that conforms makes sh:not fail, so it is a negation in any context
                    dg.add_edge(idx, *shape_idx, PosNeg::Neg);
                    if !cache.contains(shape_idx) {
                        cache.insert(*shape_idx);
                        shape.add_edges(*shape_idx, dg, posneg, ir, cache);
                    }
                }
            },
            IRComponent::Xone(xone) => {
                for shape_idx in xone.shapes() {
                    if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
                        // A shape that conforms can make sh:xone fail, so it is a negation in any context
                        dg.add_edge(idx, *shape_idx, PosNeg::Neg);
                        if cache.contains(shape_idx) {
                            continue;
                        }
                        cache.insert(*shape_idx);
                        shape.add_edges(*shape_idx, dg, posneg, ir, cache);
                    }
                }
            },
            IRComponent::Node(node) => add_shape_edges(idx, node.shape(), dg, posneg, ir, cache),
            IRComponent::MemberShape(members) => add_shape_edges(idx, members.shape(), dg, posneg, ir, cache),
            IRComponent::SomeValue(some) => add_shape_edges(idx, some.shape(), dg, posneg, ir, cache),
            IRComponent::ReifierShape(reifiers) => add_shape_edges(idx, reifiers.shape(), dg, posneg, ir, cache),
            IRComponent::QualifiedValueShape(qvs) => {
                // With sh:qualifiedMaxCount, a value node that conforms can make it fail, as in sh:xone
                let shape_posneg = if qvs.qualified_max_count().is_some() {
                    PosNeg::Neg
                } else {
                    posneg
                };
                dg.add_edge(idx, *qvs.shape(), shape_posneg);
                // A value node is counted only if it does not conform to a sibling shape, as in sh:not
                for sibling in qvs.siblings() {
                    dg.add_edge(idx, *sibling, PosNeg::Neg);
                }
            },
            IRComponent::Deactivated(d) => d.is_deactivated().add_edges(idx, dg, posneg, ir, cache),
            IRComponent::Expression(e) => e.expr().add_edges(idx, dg, posneg, ir, cache),
            IRComponent::NodeByExpression(nbe) => nbe.expr().add_edges(idx, dg, posneg, ir, cache),
            IRComponent::Class(_)
            | IRComponent::Datatype(_)
            | IRComponent::NodeKind(_)
            | IRComponent::MinCount(_)
            | IRComponent::MaxCount(_)
            | IRComponent::MinExclusive(_)
            | IRComponent::MaxExclusive(_)
            | IRComponent::MinInclusive(_)
            | IRComponent::MaxInclusive(_)
            | IRComponent::MinLength(_)
            | IRComponent::MaxLength(_)
            | IRComponent::Pattern(_)
            | IRComponent::UniqueLang(_)
            | IRComponent::SingleLine(_)
            | IRComponent::MinListLength(_)
            | IRComponent::MaxListLength(_)
            | IRComponent::UniqueMembers(_)
            | IRComponent::LanguageIn(_)
            | IRComponent::Equals(_)
            | IRComponent::Disjoint(_)
            | IRComponent::LessThan(_)
            | IRComponent::LessThanOrEquals(_)
            | IRComponent::SubsetOf(_)
            | IRComponent::HasValue(_)
            | IRComponent::In(_)
            | IRComponent::RootClass(_)
            | IRComponent::UniqueValuesFor(_)
            | IRComponent::Closed(_)
            | IRComponent::BasicSparql(_) => {},
        }
    }
}

fn add_shape_edges(
    idx: ShapeLabelIdx,
    shape_idx: &ShapeLabelIdx,
    dg: &mut DependencyGraph,
    posneg: PosNeg,
    ir: &IRSchema,
    cache: &mut HashSet<ShapeLabelIdx>,
) {
    if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
        dg.add_edge(idx, *shape_idx, posneg);
        if cache.insert(*shape_idx) {
            shape.add_edges(*shape_idx, dg, posneg, ir, cache);
        }
    }
}

/// As [`add_shape_edges`], for a shape that makes `idx` conform if it fails.
pub(super) fn add_negative_shape_edges(
    idx: ShapeLabelIdx,
    shape_idx: &ShapeLabelIdx,
    dg: &mut DependencyGraph,
    posneg: PosNeg,
    ir: &IRSchema,
    cache: &mut HashSet<ShapeLabelIdx>,
) {
    if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
        dg.add_edge(idx, *shape_idx, PosNeg::Neg);
        if cache.insert(*shape_idx) {
            shape.add_edges(*shape_idx, dg, posneg, ir, cache);
        }
    }
}

fn register_integer<RDF: BuildRDF>(
    value: isize,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    let value = value as i128;
    let literal: RDF::Literal = value.into();
    register_term(&literal.into(), predicate, node, graph)
}

fn register_boolean<RDF: BuildRDF>(
    value: bool,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    let literal: RDF::Literal = value.into();
    register_term(&literal.into(), predicate, node, graph)
}

fn register_literal<RDF: BuildRDF>(
    value: &ConcreteLiteral,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    register_term(&Object::Literal(value.clone()).into(), predicate, node, graph)
}

fn register_iri<RDF: BuildRDF>(value: &IriS, predicate: IriS, node: &Object, graph: &mut RDF) -> Result<(), IRError> {
    register_term(&value.clone().into(), predicate, node, graph)
}

fn register_path<RDF: BuildRDF>(
    path: &SHACLPath,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    let path = graph
        .add_shacl_path(path)
        .map_err(|e| IRError::from_rdf_err::<RDF>("add the path of a constraint", e))?;
    register_term(&path, predicate, node, graph)
}

/// Writes a parameter whose value is an IRI or a list of them.
fn register_iris<RDF: BuildRDF>(iris: &[IriS], predicate: IriS, node: &Object, graph: &mut RDF) -> Result<(), IRError> {
    match iris {
        [iri] => register_iri(iri, predicate, node, graph),
        _ => register_list(iris.iter().cloned().map(Object::Iri), predicate, node, graph),
    }
}

fn register_list<RDF: BuildRDF>(
    members: impl Iterator<Item = Object>,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    let list = graph
        .add_rdf_list(members.map(Into::into).collect())
        .map_err(|e| IRError::from_rdf_err::<RDF>("add list", e))?;
    register_term(&list, predicate, node, graph)
}

pub(super) fn register_shape<RDF: BuildRDF>(
    shape: &ShapeLabelIdx,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
    shape_map: &HashMap<ShapeLabelIdx, IRShape>,
) -> Result<(), IRError> {
    let shape = shape_map.get(shape).ok_or(IRError::ShapeNotFound(*shape))?;
    register_term(&shape.id().clone().into(), predicate, node, graph)
}

fn register_shapes<RDF: BuildRDF>(
    shapes: &[ShapeLabelIdx],
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
    shape_map: &HashMap<ShapeLabelIdx, IRShape>,
) -> Result<(), IRError> {
    let ids = shapes.iter().map(|idx| {
        let shape = shape_map.get(idx).ok_or(IRError::ShapeNotFound(*idx))?;
        Ok(shape.id().clone())
    });
    let ids: Vec<_> = ids.collect::<Result<_, IRError>>()?;
    register_list(ids.into_iter(), predicate, node, graph)
}

fn register_term<RDF: BuildRDF>(
    value: &RDF::Term,
    predicate: IriS,
    node: &Object,
    graph: &mut RDF,
) -> Result<(), IRError> {
    let node: RDF::Subject = node.clone().try_into().unwrap_or_else(|_| unreachable!());
    graph
        .add_triple(node, predicate, value.clone())
        .map_err(|e| IRError::from_rdf_err::<RDF>("add triple", e))
}

impl From<&IRComponent> for IriS {
    fn from(value: &IRComponent) -> Self {
        match value {
            IRComponent::Class(_) => ShaclVocab::sh_class_constraint_component(),
            IRComponent::Datatype(_) => ShaclVocab::sh_datatype_constraint_component(),
            IRComponent::NodeKind(_) => ShaclVocab::sh_node_kind_constraint_component(),
            IRComponent::MinCount(_) => ShaclVocab::sh_min_count_constraint_component(),
            IRComponent::MaxCount(_) => ShaclVocab::sh_max_count_constraint_component(),
            IRComponent::MinExclusive(_) => ShaclVocab::sh_min_exclusive_constraint_component(),
            IRComponent::MaxExclusive(_) => ShaclVocab::sh_max_exclusive_constraint_component(),
            IRComponent::MinInclusive(_) => ShaclVocab::sh_min_inclusive_constraint_component(),
            IRComponent::MaxInclusive(_) => ShaclVocab::sh_max_inclusive_constraint_component(),
            IRComponent::MinLength(_) => ShaclVocab::sh_min_length_constraint_component(),
            IRComponent::MaxLength(_) => ShaclVocab::sh_max_length_constraint_component(),
            IRComponent::Pattern(_) => ShaclVocab::sh_pattern_constraint_component(),
            IRComponent::UniqueLang(_) => ShaclVocab::sh_unique_lang_constraint_component(),
            IRComponent::SingleLine(_) => ShaclVocab::sh_single_line_constraint_component(),
            IRComponent::LanguageIn(_) => ShaclVocab::sh_language_in_constraint_component(),
            IRComponent::MemberShape(_) => ShaclVocab::sh_member_shape_constraint_component(),
            IRComponent::MinListLength(_) => ShaclVocab::sh_min_list_length_constraint_component(),
            IRComponent::MaxListLength(_) => ShaclVocab::sh_max_list_length_constraint_component(),
            IRComponent::UniqueMembers(_) => ShaclVocab::sh_unique_members_constraint_component(),
            IRComponent::Equals(_) => ShaclVocab::sh_equals_constraint_component(),
            IRComponent::Disjoint(_) => ShaclVocab::sh_disjoint_constraint_component(),
            IRComponent::LessThan(_) => ShaclVocab::sh_less_than_constraint_component(),
            IRComponent::LessThanOrEquals(_) => ShaclVocab::sh_less_than_or_equals_constraint_component(),
            IRComponent::SubsetOf(_) => ShaclVocab::sh_subset_of_constraint_component(),
            IRComponent::Or(_) => ShaclVocab::sh_or_constraint_component(),
            IRComponent::And(_) => ShaclVocab::sh_and_constraint_component(),
            IRComponent::Not(_) => ShaclVocab::sh_not_constraint_component(),
            IRComponent::Xone(_) => ShaclVocab::sh_xone_constraint_component(),
            IRComponent::Node(_) => ShaclVocab::sh_node_constraint_component(),
            IRComponent::SomeValue(_) => ShaclVocab::sh_some_value_constraint_component(),
            IRComponent::ReifierShape(_) => ShaclVocab::sh_reifier_shape_constraint_component(),
            IRComponent::HasValue(_) => ShaclVocab::sh_has_value_constraint_component(),
            IRComponent::In(_) => ShaclVocab::sh_in_constraint_component(),
            IRComponent::RootClass(_) => ShaclVocab::sh_root_class_constraint_component(),
            IRComponent::UniqueValuesFor(_) => ShaclVocab::sh_unique_values_for_constraint_component(),
            IRComponent::QualifiedValueShape(_) => ShaclVocab::sh_qualified_value_shape_constraint_component(),
            IRComponent::Closed(_) => ShaclVocab::sh_closed_constraint_component(),
            IRComponent::Deactivated(_) => ShaclVocab::sh_deactivated_constraint_component(),
            IRComponent::Expression(_) => ShaclVocab::sh_expression_constraint_component(),
            IRComponent::NodeByExpression(_) => ShaclVocab::sh_node_by_expression_constraint_component(),
            IRComponent::BasicSparql(sparql) => sparql
                .invocation()
                .map_or_else(ShaclVocab::sh_sparql_constraint_component, |invocation| {
                    invocation.component.clone()
                }),
        }
    }
}

impl Display for IRComponent {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            IRComponent::Class(cls) => write!(f, " {cls}"),
            IRComponent::Datatype(dt) => write!(f, " {dt}"),
            IRComponent::NodeKind(nk) => write!(f, " {nk}"),
            IRComponent::MinCount(n) => write!(f, " {n}"),
            IRComponent::MaxCount(mn) => write!(f, " {mn}"),
            IRComponent::MinExclusive(n) => write!(f, " {n}"),
            IRComponent::MaxExclusive(n) => write!(f, " {n}"),
            IRComponent::MinInclusive(n) => write!(f, " {n}"),
            IRComponent::MaxInclusive(n) => write!(f, " {n}"),
            IRComponent::MinLength(n) => write!(f, " {n}"),
            IRComponent::MaxLength(n) => write!(f, " {n}"),
            IRComponent::Pattern(pt) => write!(f, " {pt}"),
            IRComponent::UniqueLang(ul) => write!(f, " {ul}"),
            IRComponent::SingleLine(sl) => write!(f, " {sl}"),
            IRComponent::LanguageIn(l) => write!(f, " {l}"),
            IRComponent::MemberShape(ms) => write!(f, " {ms}"),
            IRComponent::MinListLength(n) => write!(f, " {n}"),
            IRComponent::MaxListLength(n) => write!(f, " {n}"),
            IRComponent::UniqueMembers(um) => write!(f, " {um}"),
            IRComponent::Equals(e) => write!(f, " {e}"),
            IRComponent::Disjoint(p) => write!(f, " {p}"),
            IRComponent::LessThan(p) => write!(f, " {p}"),
            IRComponent::LessThanOrEquals(p) => write!(f, " {p}"),
            IRComponent::SubsetOf(p) => write!(f, " {p}"),
            IRComponent::Or(or) => write!(f, " {or}"),
            IRComponent::And(and) => write!(f, " {and}"),
            IRComponent::Not(not) => write!(f, " {not}"),
            IRComponent::Xone(xone) => write!(f, " {xone}"),
            IRComponent::Node(n) => write!(f, " {n}"),
            IRComponent::SomeValue(sv) => write!(f, " {sv}"),
            IRComponent::ReifierShape(rs) => write!(f, " {rs}"),
            IRComponent::HasValue(v) => write!(f, " HasValue({v})"),
            IRComponent::In(vs) => write!(f, " {vs}"),
            IRComponent::RootClass(rc) => write!(f, " {rc}"),
            IRComponent::UniqueValuesFor(uv) => write!(f, " {uv}"),
            IRComponent::QualifiedValueShape(qvs) => write!(f, " {qvs}"),
            IRComponent::Closed(closed) => write!(f, "{closed}"),
            IRComponent::Deactivated(deactivated) => write!(f, "{deactivated}"),
            IRComponent::Expression(expression) => write!(f, " {expression}"),
            IRComponent::NodeByExpression(nbe) => write!(f, " {nbe}"),
            IRComponent::BasicSparql(sparql) => write!(f, " {sparql}"),
        }
    }
}

/// Fails if the query of a SPARQL-based constraint breaks a restriction of pre-binding.
#[cfg(feature = "sparql-constraints")]
fn check_prebinding(select: &str, prefixes: Option<&prefixmap::PrefixMap>) -> Result<(), IRError> {
    let header: String = prefixes
        .map(|p| {
            p.iter()
                .map(|(prefix, iri)| format!("PREFIX {prefix}: <{iri}>\n"))
                .collect()
        })
        .unwrap_or_default();
    match super::prebinding::prebinding_violation(&format!("{header}{select}"), &["this"]) {
        Some(violation) => Err(IRError::SparqlPrebinding {
            query: select.to_owned(),
            violation: violation.to_string(),
        }),
        None => Ok(()),
    }
}
