use super::shape_expr::{ShapeExpr, ShapeExprWrapper};
use crate::Annotation;
use crate::ShapeExprLabel;
use crate::ast::serialize_string_or_struct;
use prefixmap::DerefIri;
use prefixmap::error::DerefError;
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fmt::{Formatter, Result as FmtResult};

/// The type of a declaration in ShExJ.
const SHAPE_DECL: &str = "ShapeDecl";

#[derive(Serialize, Debug, PartialEq, Clone)]
pub struct ShapeDecl {
    #[serde(rename = "type")]
    pub type_: String,

    pub id: ShapeExprLabel,

    #[serde(rename = "abstract")]
    pub is_abstract: bool,

    #[serde(rename = "shapeExpr", serialize_with = "serialize_string_or_struct")]
    pub shape_expr: ShapeExpr,
}

/// Reads `{ "type": "ShapeDecl", "id": …, "shapeExpr": { … } }`, and the form of ShEx 2.1, in which a shape
/// expression has the label itself: `{ "type": "Shape", "id": …, "expression": … }`.
impl<'de> Deserialize<'de> for ShapeDecl {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ShapeDeclVisitor)
    }
}

struct ShapeDeclVisitor;

impl<'de> Visitor<'de> for ShapeDeclVisitor {
    type Value = ShapeDecl;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("a shape expression with a label")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<ShapeDecl, M::Error> {
        let (mut type_, mut id, mut is_abstract) = (None, None, false);
        // A declaration and a `ShapeNot` both have a `shapeExpr`
        let mut shape_expr: Option<ShapeExprWrapper> = None;
        let mut others = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "type" => type_ = Some(map.next_value::<String>()?),
                "id" => id = Some(map.next_value()?),
                "abstract" => is_abstract = map.next_value()?,
                "shapeExpr" => shape_expr = Some(map.next_value()?),
                _ => {
                    others.insert(key, map.next_value()?);
                },
            }
        }
        let type_ = type_.ok_or_else(|| Error::missing_field("type"))?;
        let id = id.ok_or_else(|| Error::missing_field("id"))?;
        let shape_expr = shape_expr.ok_or_else(|| Error::missing_field("shapeExpr"));
        if type_ == SHAPE_DECL {
            return Ok(ShapeDecl::new(id, shape_expr?.se, is_abstract));
        }
        let shape_expr = if type_ == "ShapeNot" {
            ShapeExpr::shape_not(shape_expr?.se)
        } else {
            others.insert("type".to_owned(), Value::String(type_));
            ShapeExpr::deserialize(Value::Object(others)).map_err(Error::custom)?
        };
        Ok(ShapeDecl::new(id, shape_expr, false))
    }
}

impl ShapeDecl {
    pub fn id(&self) -> &ShapeExprLabel {
        &self.id
    }

    pub fn new(label: ShapeExprLabel, shape_expr: ShapeExpr, is_abstract: bool) -> Self {
        ShapeDecl {
            type_: SHAPE_DECL.to_owned(),
            is_abstract,
            id: label,
            shape_expr,
        }
    }

    #[must_use]
    pub fn with_is_abstract(mut self, is_abstract: bool) -> Self {
        self.is_abstract = is_abstract;
        self
    }

    pub fn add_annotation(&mut self, annotation: Annotation) {
        self.shape_expr.add_annotation(annotation);
    }
}

impl DerefIri for ShapeDecl {
    fn deref_iri(
        self,
        base: Option<&rudof_iri::IriS>,
        prefixmap: Option<&prefixmap::PrefixMap>,
    ) -> Result<Self, DerefError>
    where
        Self: Sized,
    {
        let id = self.id.deref_iri(base, prefixmap)?;
        let shape_expr = self.shape_expr.deref_iri(base, prefixmap)?;
        Ok(ShapeDecl {
            type_: self.type_.clone(),
            is_abstract: self.is_abstract,
            id,
            shape_expr,
        })
    }
}
