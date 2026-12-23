use crate::ast::ASTTarget;
use crate::ast::error::ASTError;
use crate::ast::node_expr::ASTNodeExpr;
use crate::ast::{ASTComponent, ASTSchema, closed_info};
use crate::types::{ClosedInfo, ConstraintIdx, MessageMap, Overrides, Severity, ShapeOverrides};
use rudof_rdf::rdf_core::term::Object;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ASTNodeShape {
    id: Object,
    components: Vec<ASTComponent>,
    targets: Vec<ASTTarget>,
    property_shapes: Vec<Object>,
    conditions: Vec<Object>,
    overrides: ShapeOverrides<ASTNodeExpr>,
    // closed: bool,
    // ignored_properties: Vec<IriRef>,
    message: Option<MessageMap>,
    severity: Option<Severity>,
    name: Option<MessageMap>,
    description: Option<MessageMap>,
    group: Option<Object>,
    // source_iri: Option<IriRef>,
}

impl ASTNodeShape {
    pub fn new(id: Object) -> Self {
        ASTNodeShape {
            id,
            components: Vec::new(),
            targets: Vec::new(),
            property_shapes: Vec::new(),
            conditions: Vec::new(),
            overrides: ShapeOverrides::default(),
            message: None,
            severity: None,
            name: None,
            description: None,
            group: None,
        }
    }

    #[must_use]
    pub fn with_targets(mut self, targets: Vec<ASTTarget>) -> Self {
        self.targets = targets;
        self
    }

    #[must_use]
    pub fn with_severity(mut self, severity: Option<Severity>) -> Self {
        self.severity = severity;
        self
    }

    #[must_use]
    pub fn with_property_shapes(mut self, property_shapes: Vec<Object>) -> Self {
        self.property_shapes = property_shapes;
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
    pub fn with_message(mut self, message: Option<MessageMap>) -> Self {
        self.message = message;
        self
    }

    pub fn id(&self) -> &Object {
        &self.id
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

    pub fn name(&self) -> Option<&MessageMap> {
        self.name.as_ref()
    }

    pub fn description(&self) -> Option<&MessageMap> {
        self.description.as_ref()
    }

    pub fn message(&self) -> Option<&MessageMap> {
        self.message.as_ref()
    }

    pub fn is_deactivated(&self) -> Option<&ASTNodeExpr> {
        for component in &self.components {
            if let ASTComponent::Deactivated(expr) = component {
                return Some(expr);
            }
        }
        None
    }

    pub fn get_closed_info(&self, ast: &ASTSchema) -> Result<ClosedInfo, ASTError> {
        closed_info(self.components(), self.property_shapes(), ast)
    }

    pub fn group(&self) -> Option<&Object> {
        self.group.as_ref()
    }
}

impl Display for ASTNodeShape {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(severity) = self.severity() {
            write!(f, "{severity} ")?;
        }
        writeln!(f, "{{")?;
        for target in self.targets.iter() {
            writeln!(f, "\t{target}")?
        }
        for condition in self.conditions().iter() {
            writeln!(f, "\tCondition {condition}")?
        }
        for prop in self.property_shapes().iter() {
            writeln!(f, "\t{prop}")?
        }
        for component in self.components().iter() {
            writeln!(f, "\t{component}")?
        }
        writeln!(f, "}}")
    }
}
