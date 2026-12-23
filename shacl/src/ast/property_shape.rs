use crate::ast::ASTTarget;
use crate::ast::error::ASTError;
use crate::ast::node_expr::ASTNodeExpr;
use crate::ast::{ASTComponent, ASTSchema, closed_info};
use crate::ir::OrderValue;
use crate::types::{ClosedInfo, ConstraintIdx, MessageMap, Overrides, Severity, ShapeOverrides};
use rudof_rdf::rdf_core::SHACLPath;
use rudof_rdf::rdf_core::term::Object;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ASTPropertyShape {
    id: Object,
    path: SHACLPath,
    components: Vec<ASTComponent>,
    targets: Vec<ASTTarget>,
    property_shapes: Vec<Object>,
    conditions: Vec<Object>,
    overrides: ShapeOverrides<ASTNodeExpr>,
    closed: bool,
    // ignored_properties: Vec<IriRef>,
    message: Option<MessageMap>,
    severity: Option<Severity>,
    name: Option<MessageMap>,
    description: Option<MessageMap>,
    order: Option<OrderValue>,
    group: Option<Object>,
    // source_iri: Option<IriRef>,
    // annotations: Vec<(IriRef, RDFNode)>
    /// `sh:values`, which needs a predicate path.
    values: Option<ASTNodeExpr>,
    /// `sh:defaultValue`, which needs a predicate path.
    default_value: Option<ASTNodeExpr>,
}

impl ASTPropertyShape {
    pub fn new(id: Object, path: SHACLPath) -> Self {
        ASTPropertyShape {
            id,
            path,
            components: Vec::new(),
            targets: Vec::new(),
            property_shapes: Vec::new(),
            conditions: Vec::new(),
            overrides: ShapeOverrides::default(),
            closed: false,
            message: None,
            severity: None,
            name: None,
            description: None,
            order: None,
            group: None,
            default_value: None,
            values: None,
        }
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
    pub fn with_severity(mut self, severity: Option<Severity>) -> Self {
        self.severity = severity;
        self
    }

    #[must_use]
    pub fn with_targets(mut self, targets: Vec<ASTTarget>) -> Self {
        self.targets = targets;
        self
    }

    #[must_use]
    pub fn with_property_shapes(mut self, property_shape: Vec<Object>) -> Self {
        self.property_shapes = property_shape;
        self
    }

    #[must_use]
    pub fn with_conditions(mut self, conditions: Vec<Object>) -> Self {
        self.conditions = conditions;
        self
    }

    #[must_use]
    pub fn with_components(mut self, components: Vec<ASTComponent>) -> Self {
        self.components = components;
        self
    }

    pub(crate) fn extend_constraints(
        &mut self,
        constraints: impl IntoIterator<Item = (ASTComponent, Option<Overrides<ASTNodeExpr>>)>,
    ) {
        for (component, overrides) in constraints {
            self.overrides
                .insert(ConstraintIdx::Component(self.components.len()), overrides);
            self.components.push(component);
        }
    }

    pub(crate) fn extend_property_shapes(
        &mut self,
        property_shapes: impl IntoIterator<Item = (Object, Option<Overrides<ASTNodeExpr>>)>,
    ) {
        for (shape, overrides) in property_shapes {
            self.overrides
                .insert(ConstraintIdx::Property(self.property_shapes.len()), overrides);
            self.property_shapes.push(shape);
        }
    }

    #[must_use]
    pub fn with_closed(mut self, closed: bool) -> Self {
        self.closed = closed;
        self
    }

    #[must_use]
    pub fn with_message(mut self, message: Option<MessageMap>) -> Self {
        self.message = message;
        self
    }

    #[must_use]
    pub fn with_values(mut self, values: Option<ASTNodeExpr>) -> Self {
        self.values = values;
        self
    }

    #[must_use]
    pub fn with_default_value(mut self, default_value: Option<ASTNodeExpr>) -> Self {
        self.default_value = default_value;
        self
    }

    pub fn values(&self) -> Option<&ASTNodeExpr> {
        self.values.as_ref()
    }

    pub fn default_value(&self) -> Option<&ASTNodeExpr> {
        self.default_value.as_ref()
    }

    pub fn id(&self) -> &Object {
        &self.id
    }

    pub fn path(&self) -> &SHACLPath {
        &self.path
    }

    pub fn name(&self) -> Option<&MessageMap> {
        self.name.as_ref()
    }

    pub fn description(&self) -> Option<&MessageMap> {
        self.description.as_ref()
    }

    pub fn is_closed(&self) -> &bool {
        &self.closed
    }

    pub fn is_deactivated(&self) -> Option<&ASTNodeExpr> {
        for component in &self.components {
            if let ASTComponent::Deactivated(ne) = component {
                return Some(ne);
            }
        }
        None
    }

    pub fn severity(&self) -> Option<&Severity> {
        self.severity.as_ref()
    }

    pub fn components(&self) -> &Vec<ASTComponent> {
        &self.components
    }

    pub fn targets(&self) -> &Vec<ASTTarget> {
        &self.targets
    }

    pub fn property_shapes(&self) -> &Vec<Object> {
        &self.property_shapes
    }

    /// The shapes that a focus node has to conform to, or else this shape is ignored for it.
    pub fn conditions(&self) -> &Vec<Object> {
        &self.conditions
    }

    /// What single constraints of the shape declare for themselves.
    pub fn overrides(&self) -> &ShapeOverrides<ASTNodeExpr> {
        &self.overrides
    }

    pub fn order(&self) -> Option<&OrderValue> {
        self.order.as_ref()
    }

    pub fn group(&self) -> Option<&Object> {
        self.group.as_ref()
    }

    pub fn message(&self) -> Option<&MessageMap> {
        self.message.as_ref()
    }

    pub fn get_closed_info(&self, ast: &ASTSchema) -> Result<ClosedInfo, ASTError> {
        closed_info(self.components(), self.property_shapes(), ast)
    }
}

impl Display for ASTPropertyShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(severity) = self.severity() {
            write!(f, "{severity} ")?;
        }
        writeln!(f, "{{")?;
        writeln!(f, "\tPropertyShape")?;
        writeln!(f, "\tpath: {}", self.path)?;
        for target in self.targets.iter() {
            writeln!(f, "\t{target}")?
        }
        if self.closed {
            writeln!(f, "\tclosed: {}", self.closed)?
        }
        for condition in self.conditions.iter() {
            writeln!(f, "\tCondition {condition}")?
        }
        for property in self.property_shapes.iter() {
            writeln!(f, "\tProperty {property}")?
        }
        for message in self.message.iter() {
            writeln!(f, "\tMessage {message}")?
        }

        for component in self.components.iter() {
            writeln!(f, "\t{component}")?
        }
        if let Some(v) = &self.values {
            writeln!(f, "\tvalues: {v}")?;
        }
        if let Some(v) = &self.default_value {
            writeln!(f, "\tdefault value: {v}")?;
        }
        write!(f, "}}")
    }
}
