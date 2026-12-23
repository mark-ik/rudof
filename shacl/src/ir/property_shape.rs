use crate::ast::{ASTPropertyShape, ASTSchema};
use crate::ir::IRTarget;
use crate::ir::component::{IRComponent, add_negative_shape_edges, register_shape};
use crate::ir::dg::{DependencyGraph, PosNeg};
use crate::ir::error::IRError;
use crate::ir::schema::IRSchema;
use crate::ir::shape::IRShape;
use crate::ir::shape_label_idx::ShapeLabelIdx;
use crate::ir::{IRNodeExpr, OrderValue};
use crate::types::{ClosedInfo, MessageMap, Severity, ShapeOverrides};
use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::term::literal::{ConcreteLiteral, NumericLiteral};
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
use rudof_rdf::rdf_core::{BuildRDF, SHACLPath};
use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone)]
pub struct IRPropertyShape {
    id: Object,
    path: SHACLPath,
    components: Vec<IRComponent>,
    targets: Vec<IRTarget>,
    property_shapes: Vec<ShapeLabelIdx>,
    conditions: Vec<ShapeLabelIdx>,
    overrides: ShapeOverrides<IRNodeExpr>,
    closed_info: ClosedInfo,
    deactivated: Option<IRNodeExpr>,
    // SHACL 1.2: node expressions that add value nodes, for a predicate path only
    values: Option<IRNodeExpr>,
    default_value: Option<IRNodeExpr>,
    message: Option<MessageMap>,
    severity: Option<Severity>,

    name: Option<MessageMap>,
    description: Option<MessageMap>,
    order: Option<OrderValue>,
    group: Option<Object>,
    // source_iri: Option<S::IRI>,
    // annotations: Vec<(S::IRI, S::Term)>,
}

impl IRPropertyShape {
    pub fn new(id: Object, path: SHACLPath, closed_info: ClosedInfo) -> Self {
        IRPropertyShape {
            id,
            path,
            components: Vec::new(),
            targets: Vec::new(),
            property_shapes: Vec::new(),
            conditions: Vec::new(),
            overrides: ShapeOverrides::default(),
            closed_info,
            deactivated: None,
            values: None,
            default_value: None,
            message: None,
            severity: None,
            name: None,
            description: None,
            order: None,
            group: None,
        }
    }

    #[must_use]
    pub fn with_components(mut self, components: Vec<IRComponent>) -> Self {
        self.components = components;
        self
    }
    #[must_use]
    pub fn with_targets(mut self, targets: Vec<IRTarget>) -> Self {
        self.targets = targets;
        self
    }
    #[must_use]
    pub fn with_property_shapes(mut self, property_shapes: Vec<ShapeLabelIdx>) -> Self {
        self.property_shapes = property_shapes;
        self
    }
    #[must_use]
    pub fn with_conditions(mut self, conditions: Vec<ShapeLabelIdx>) -> Self {
        self.conditions = conditions;
        self
    }

    #[must_use]
    pub fn with_overrides(mut self, overrides: ShapeOverrides<IRNodeExpr>) -> Self {
        self.overrides = overrides;
        self
    }

    #[must_use]
    pub fn with_deactivated(mut self, deactivated: Option<IRNodeExpr>) -> Self {
        self.deactivated = deactivated;
        self
    }
    #[must_use]
    pub fn with_values(mut self, values: Option<IRNodeExpr>) -> Self {
        self.values = values;
        self
    }
    #[must_use]
    pub fn with_default_value(mut self, default_value: Option<IRNodeExpr>) -> Self {
        self.default_value = default_value;
        self
    }
    #[must_use]
    pub fn with_severity(mut self, severity: Option<Severity>) -> Self {
        self.severity = severity;
        self
    }

    #[must_use]
    pub fn with_name(mut self, name: Option<MessageMap>) -> Self {
        self.name = name;
        self
    }
    #[must_use]
    pub fn with_description(mut self, description: Option<MessageMap>) -> Self {
        self.description = description;
        self
    }
    #[must_use]
    pub fn with_order(mut self, order: Option<OrderValue>) -> Self {
        self.order = order;
        self
    }

    #[must_use]
    pub fn with_group(mut self, group: Option<Object>) -> Self {
        self.group = group;
        self
    }

    #[must_use]
    pub fn with_message(mut self, message: Option<MessageMap>) -> Self {
        self.message = message;
        self
    }

    pub fn id(&self) -> &Object {
        &self.id
    }

    pub fn closed(&self) -> bool {
        self.closed_info.is_closed()
    }

    pub fn allowed_properties(&self) -> HashSet<IriS> {
        self.closed_info.allowed_properties().unwrap_or_default()
    }

    pub fn path(&self) -> &SHACLPath {
        &self.path
    }

    pub fn deactivated(&self) -> Option<&IRNodeExpr> {
        self.deactivated.as_ref()
    }

    /// The `sh:values` expression, whose output nodes are value nodes too.
    pub fn values(&self) -> Option<&IRNodeExpr> {
        self.values.as_ref()
    }

    /// The `sh:defaultValue` expression, whose output nodes are the value nodes when there are no others.
    pub fn default_value(&self) -> Option<&IRNodeExpr> {
        self.default_value.as_ref()
    }

    pub fn severity(&self) -> &Severity {
        match &self.severity {
            None => &Severity::Violation,
            Some(severity) => severity,
        }
    }

    pub fn components(&self) -> &Vec<IRComponent> {
        &self.components
    }

    #[cfg(feature = "sparql-constraints")]
    pub(crate) fn components_mut(&mut self) -> &mut Vec<IRComponent> {
        &mut self.components
    }

    pub fn targets(&self) -> &Vec<IRTarget> {
        &self.targets
    }

    pub fn property_shapes(&self) -> &Vec<ShapeLabelIdx> {
        &self.property_shapes
    }

    /// The shapes that a focus node has to conform to, or else this shape is ignored for it.
    pub fn conditions(&self) -> &Vec<ShapeLabelIdx> {
        &self.conditions
    }

    /// What single constraints of the shape declare for themselves.
    pub fn overrides(&self) -> &ShapeOverrides<IRNodeExpr> {
        &self.overrides
    }

    pub fn message(&self) -> Option<&MessageMap> {
        self.message.as_ref()
    }

    pub fn name(&self) -> Option<&MessageMap> {
        self.name.as_ref()
    }

    pub fn description(&self) -> Option<&MessageMap> {
        self.description.as_ref()
    }

    pub fn order(&self) -> Option<&OrderValue> {
        self.order.as_ref()
    }
}

impl IRPropertyShape {
    pub fn compile(shape: &ASTPropertyShape, ast: &ASTSchema, ir: &mut IRSchema) -> Result<Self, IRError> {
        let mut compiled_components = Vec::new();
        for component in shape.components() {
            let component = IRComponent::compile(component, ast, ir)?;
            if matches!(component, IRComponent::ReifierShape(_)) && shape.path().pred().is_none() {
                return Err(IRError::InvalidReifierShapePath {
                    shape: Box::new(shape.id().clone()),
                    path: Box::new(shape.path().clone()),
                });
            }
            compiled_components.push(component);
        }

        let mut compiled_prop_shapes = Vec::new();
        for prop_shape in shape.property_shapes() {
            let idx = ir.register_shape(prop_shape, None, ast)?;
            compiled_prop_shapes.push(idx);
        }

        let conditions = ir.register_shapes(shape.conditions().clone(), ast)?;

        let overrides = shape.overrides().try_map(|expr| IRNodeExpr::compile(expr, ast, ir))?;

        let closed_info = shape.get_closed_info(ast)?;

        let compiled_targets = shape
            .targets()
            .iter()
            .map(|target| IRTarget::compile(target, ast, ir))
            .collect::<Result<Vec<_>, _>>()?;

        let deactivated = shape
            .is_deactivated()
            .map(|ne| IRNodeExpr::compile(ne, ast, ir))
            .transpose()?;

        if (shape.values().is_some() || shape.default_value().is_some())
            && !matches!(shape.path(), SHACLPath::Predicate { .. })
        {
            return Err(IRError::ValuesNeedPredicatePath {
                shape: Box::new(shape.id().clone()),
                path: Box::new(shape.path().clone()),
            });
        }
        let values = shape.values().map(|ne| IRNodeExpr::compile(ne, ast, ir)).transpose()?;
        let default_value = shape
            .default_value()
            .map(|ne| IRNodeExpr::compile(ne, ast, ir))
            .transpose()?;

        let compiled_prop_shape = IRPropertyShape::new(shape.id().clone(), shape.path().to_owned(), closed_info)
            .with_components(compiled_components)
            .with_targets(compiled_targets)
            .with_property_shapes(compiled_prop_shapes)
            .with_conditions(conditions)
            .with_overrides(overrides)
            .with_deactivated(deactivated)
            .with_values(values)
            .with_default_value(default_value)
            .with_severity(shape.severity().cloned())
            .with_name(shape.name().cloned())
            .with_description(shape.description().cloned())
            .with_order(shape.order().cloned())
            .with_group(shape.group().cloned())
            .with_message(shape.message().cloned());

        Ok(compiled_prop_shape)
    }
}

impl IRPropertyShape {
    // Register the property shape in the RDF graph
    // This is used for serializing the IR back to RDF
    pub fn register<RDF: BuildRDF>(
        &self,
        graph: &mut RDF,
        shapes_map: &HashMap<ShapeLabelIdx, IRShape>,
    ) -> Result<(), IRError> {
        let id: RDF::Subject = self.id.clone().try_into().unwrap_or_else(|_| unreachable!());
        graph
            .add_type(id.clone(), ShaclVocab::sh_property_shape())
            .map_err(|e| IRError::from_rdf_err::<RDF>("add type", e))?;

        if let Some(name) = &self.name {
            name.iter_literals().try_for_each(|lit| {
                graph
                    .add_triple::<_, _, RDF::Literal>(id.clone(), ShaclVocab::sh_name(), lit.into())
                    .map_err(IRError::add_triple::<RDF>)
            })?;
        }

        if let Some(description) = &self.description {
            description.iter_literals().try_for_each(|lit| {
                graph
                    .add_triple::<_, _, RDF::Literal>(id.clone(), ShaclVocab::sh_description(), lit.into())
                    .map_err(IRError::add_triple::<RDF>)
            })?;
        }

        if let Some(order) = &self.order {
            let lit: RDF::Literal = match order {
                OrderValue::Integer(i) => (*i).into(),
                OrderValue::Decimal(d) => {
                    let decimal_literal = ConcreteLiteral::NumericLiteral(NumericLiteral::Decimal(*d));
                    let literal: RDF::Literal = <ConcreteLiteral as Into<RDF::Literal>>::into(decimal_literal);
                    literal
                },
            };

            graph
                .add_triple(id.clone(), ShaclVocab::sh_order(), lit)
                .map_err(IRError::add_triple::<RDF>)?;
        }

        if let Some(group) = &self.group {
            graph
                .add_triple(id.clone(), ShaclVocab::sh_group(), group.clone())
                .map_err(IRError::add_triple::<RDF>)?;
        }

        let path = graph
            .add_shacl_path(&self.path)
            .map_err(|e| IRError::from_rdf_err::<RDF>("add path", e))?;
        graph
            .add_triple(id.clone(), ShaclVocab::sh_path(), path)
            .map_err(IRError::add_triple::<RDF>)?;

        for (property, expr) in [
            (ShaclVocab::sh_values(), &self.values),
            (ShaclVocab::sh_default_value(), &self.default_value),
        ] {
            if let Some(expr) = expr {
                let value = expr.register(graph, shapes_map)?;
                graph
                    .add_triple(id.clone(), property, value)
                    .map_err(IRError::add_triple::<RDF>)?;
            }
        }

        self.components
            .iter()
            .try_for_each(|component| component.register(&self.id, graph, shapes_map))?;

        self.targets
            .iter()
            .try_for_each(|target| target.register(&self.id, graph, shapes_map))?;

        self.conditions
            .iter()
            .try_for_each(|idx| register_shape(idx, ShaclVocab::sh_condition(), &self.id, graph, shapes_map))?;

        if let Some(severity) = &self.severity {
            graph
                .add_triple::<_, _, IriS>(id.clone(), ShaclVocab::sh_severity(), severity.clone().into())
                .map_err(IRError::add_triple::<RDF>)?;
        }

        Ok(())
    }
}

impl IRPropertyShape {
    pub fn add_edges(
        &self,
        idx: ShapeLabelIdx,
        dg: &mut DependencyGraph,
        posneg: PosNeg,
        ir: &IRSchema,
        cache: &mut HashSet<ShapeLabelIdx>,
    ) {
        for component in &self.components {
            component.add_edges(idx, dg, posneg, ir, cache);
        }

        for expr in self.overrides.expressions() {
            expr.add_edges(idx, dg, posneg, ir, cache);
        }

        for target in &self.targets {
            target.add_edges(idx, dg, posneg, ir, cache);
        }

        for condition in &self.conditions {
            // A condition that fails makes this shape conform, so it is a negation in any context
            add_negative_shape_edges(idx, condition, dg, posneg, ir, cache);
        }

        for expr in self.values.iter().chain(&self.default_value) {
            expr.add_edges(idx, dg, posneg, ir, cache);
        }

        for shape_idx in &self.property_shapes {
            if let Some(shape) = ir.get_shape_from_idx(shape_idx) {
                dg.add_edge(idx, *shape_idx, posneg);
                if !cache.contains(shape_idx) {
                    cache.insert(*shape_idx);
                    shape.add_edges(*shape_idx, dg, posneg, ir, cache);
                }
            }
        }
    }
}

impl Display for IRPropertyShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "PropertyShape {}", self.id())?;
        writeln!(f, " path: {}", self.path())?;
        if let Some(message) = self.message() {
            writeln!(f, " message: {message}")?;
        }
        if let Some(name) = self.name() {
            writeln!(f, " name: {name}")?;
        }
        if let Some(description) = self.description() {
            writeln!(f, " description: {description}")?;
        }
        if let Some(order) = self.order() {
            writeln!(f, " order: {order}")?;
        }

        if let Some(deactivated) = self.deactivated() {
            writeln!(f, " Deactivated: {deactivated}")?;
        }
        if let Some(values) = self.values() {
            writeln!(f, " values: {values}")?;
        }
        if let Some(default_value) = self.default_value() {
            writeln!(f, " default value: {default_value}")?;
        }
        if self.severity() != &Severity::Violation {
            writeln!(f, " Severity: {}", self.severity())?;
        }
        if self.closed() {
            writeln!(f, " closed: {}", self.closed())?;
        }
        let mut components = self.components().iter().peekable();
        if components.peek().is_some() {
            writeln!(f, "Components:")?;
            for component in components {
                writeln!(f, " - {component}")?;
            }
        }
        let mut targets = self.targets().iter().peekable();
        if targets.peek().is_some() {
            writeln!(f, "Targets:")?;
            for target in targets {
                writeln!(f, " - {target}")?;
            }
        }
        if !self.conditions().is_empty() {
            let conditions: Vec<_> = self.conditions().iter().map(ToString::to_string).collect();
            writeln!(f, " Conditions: [{}]", conditions.join(", "))?;
        }
        let mut property_shapes = self.property_shapes().iter().peekable();
        if property_shapes.peek().is_some() {
            writeln!(
                f,
                " Property Shapes: [{}]",
                property_shapes.map(ToString::to_string).collect::<Vec<_>>().join(", ")
            )?;
        }
        Ok(())
    }
}
