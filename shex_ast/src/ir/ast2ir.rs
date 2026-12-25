use super::node_constraint::NodeConstraint;
use crate::ast::cond_kind::CondKind;
use crate::ir::annotation::Annotation;
use crate::ir::external_resolver::ExternalShapeResolverRegistry;
use crate::ir::map_action_extension::MapActionExtension;
use crate::ir::map_state::MapState;
use crate::ir::object_value::ObjectValue;
use crate::ir::schema_ir::SchemaIR;
use crate::ir::sem_act::SemAct;
use crate::ir::semantic_action_context::SemanticActionContext;
use crate::ir::semantic_actions_registry::SemanticActionsRegistry;
use crate::ir::shape::Shape;
use crate::ir::shape_expr::ShapeExpr;
use crate::ir::shape_expr_info::ShapeExprLocation;
use crate::ir::shape_label::ShapeLabel;
use crate::ir::test_action_extension::TestActionExtension;
use crate::ir::value_set::ValueSet;
use crate::stack::{with_large_stack, with_stack};
use crate::{CResult, Cond, Expr, Node, Pred, ResolveMethod, ShExFormat, ShExParser, ir};
use crate::{SchemaIRError, ShapeLabelIdx, ast, ast::Schema as SchemaAST};
use crate::{ShapeExprLabel, ast::iri_exclusion::IriExclusion};
use ast::IriRefOrWildcard as ASTIriOrWildcard;
use ast::LangOrWildcard as ASTLangOrWildcard;
use ast::ShapeExpr as ASTShapeExpr;
use ast::StringOrWildcard as ASTStringOrWildcard;
use ast::TripleExpr as ASTTripleExpr;
use ast::TripleExprLabel as ASTTripleExprLabel;
use ast::ValueSetValue as ASTValueSetValue;
use ast::XsFacet as ASTXsFacet;
use ast::language_exclusion::LanguageExclusion as ASTLanguageExclusion;
use ast::literal_exclusion::LiteralExclusion as ASTLiteralExclusion;
use ir::exclusion::IriExclusion as IRIriExclusion;
use ir::exclusion::LanguageExclusion as IRLanguageExclusion;
use ir::exclusion::LiteralExclusion as IRLiteralExclusion;
use ir::value_set_value::IriOrWildcard as IRIriOrWildcard;
use ir::value_set_value::LangOrWildcard as IRLangOrWildcard;
use ir::value_set_value::StringOrWildcard as IRStringOrWildcard;
use ir::value_set_value::ValueSetValue;
use prefixmap::{IriRef, PrefixMap};
use rbe::{Cardinality, SingleCond};
use rbe::{Component, MatchCond, Max, Min, RbeStruct, RbeTable};
use rudof_iri::IriS;
use rudof_iri::error::IriSError;
use rudof_rdf::rdf_core::term::literal::NumericLiteral;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tracing::trace;

/// How deep a schema can go with its inclusions (`&label`). Without them the readers set a lower limit.
const MAX_LEVELS: usize = 512;

/// How many parts inclusions can add to a schema: with a label that includes the next one twice, and so
/// on, they double at each step.
const MAX_INCLUDED: usize = 1 << 18;

/// In how many ways a shape can extend others: the shapes that it extends, directly or through others and once
/// for each way that leads there, and the choices that the `OR`s among them leave. A check goes through all of them.
const MAX_EXTENDED: usize = 1 << 10;

#[derive(Debug, Default)]
/// AST2IR compile a Schema in AST (JSON) to IR (Intermediate Representation).
pub struct AST2IR {
    shape_decls_counter: usize,
    resolve_method: ResolveMethod,
    semantic_actions_registry: Arc<SemanticActionsRegistry>,
    triple_expr_labels: HashMap<ASTTripleExprLabel, Arc<ASTTripleExpr>>,
    /// The anonymous shapes of the declaration that is being compiled, by the address of their expression.
    anonymous_shapes: HashMap<usize, ShapeLabelIdx>,
    /// The levels and the inclusions around what is being compiled.
    levels: usize,
    inclusions: usize,
    /// The parts that inclusions have added so far.
    included: usize,
}

impl AST2IR {
    pub fn new(resolve_method: &ResolveMethod, map_state: MapState) -> Self {
        let semantic_actions_registry = SemanticActionsRegistry::new().with(vec![
            Box::new(TestActionExtension::new()),
            Box::new(MapActionExtension::new(map_state)),
        ]);
        Self::with_registry(resolve_method, Arc::new(semantic_actions_registry))
    }

    /// Build an `AST2IR` from an existing registry handle.
    ///
    /// This is the preferred constructor when the registry (and its `MapActionExtension` Arc) has
    /// already been set up by the caller, so that all conditions compiled here share the same
    /// `Arc<Mutex<MapState>>` as the registry stored in the `SchemaIR`.
    pub fn with_registry(resolve_method: &ResolveMethod, registry: Arc<SemanticActionsRegistry>) -> Self {
        Self {
            resolve_method: resolve_method.clone(),
            semantic_actions_registry: registry,
            ..Self::default()
        }
    }

    pub fn compile(
        &mut self,
        schema_ast: &SchemaAST,
        source_iri: &IriS,
        base: &Option<IriS>,
        compiled_schema: &mut SchemaIR,
        external_resolvers: &ExternalShapeResolverRegistry,
    ) -> CResult<()> {
        with_large_stack(|| self.compile_schema(schema_ast, source_iri, base, compiled_schema, external_resolvers))
    }

    fn compile_schema(
        &mut self,
        schema_ast: &SchemaAST,
        source_iri: &IriS,
        base: &Option<IriS>,
        compiled_schema: &mut SchemaIR,
        external_resolvers: &ExternalShapeResolverRegistry,
    ) -> CResult<()> {
        self.included = 0;
        // Apply the external-shape resolver registry to the root schema before any other
        // processing. Imported schemas are rewritten as they are resolved inside
        // `collect_imports_labels`. Cloning is necessary because `rewrite_ast` takes ownership;
        // it is also cheap relative to the rest of compilation.
        let rewritten_root = external_resolvers.rewrite_ast(schema_ast.clone());
        let schema_ast = &rewritten_root;

        // Collect labels of all imported schemas first, so they are available when compiling the root schema's shape expressions. This also serves as a cycle check for imports.
        let mut visited = Vec::new();

        let mut imported_asts: Vec<(SchemaAST, IriS)> = Vec::new();
        /*trace!(
            "Compiling schema from {source_iri}. Base: {}",
            base.as_ref().map(|b| b.as_str()).unwrap_or("None")
        );*/
        // trace!("Schema AST: {schema_ast:#?}");
        // Phase 1: register shape labels for every schema in the import tree (bottom-up).
        // Labels of all imported schemas must be known before compiling any shape expressions,
        // since references may cross schema boundaries.
        self.collect_imports_labels(
            schema_ast,
            source_iri,
            compiled_schema,
            &mut visited,
            base,
            &mut imported_asts,
            external_resolvers,
        )?;

        // Root schema prefixmap wins (imported schemas' prefix maps are scoped to their own file).
        compiled_schema.set_prefixmap(schema_ast.prefixmap());

        compiled_schema.set_semantic_actions_registry(self.semantic_actions_registry.clone());

        // Collect start actions
        if let Some(start_actions) = schema_ast.start_actions() {
            let mut compiled_start_acts = Vec::new();
            for sa in start_actions {
                let compiled = self.cnv_sem_action(&sa, compiled_schema.prefixes())?;
                compiled_start_acts.push(compiled);
            }
            compiled_schema.set_start_actions(compiled_start_acts);
        }
        // Before anything is compiled, as `start` can have inclusions too.
        self.triple_expr_labels.clear();
        for (ast, _) in imported_asts.iter() {
            self.collect_triple_expr_labels_schema(ast)?;
        }
        self.collect_triple_expr_labels_schema(schema_ast)?;

        // Root labels (may include `start`).

        // trace!("Collecting shape labels for root schema {source_iri}");
        let local_shapes = self.collect_shape_labels(schema_ast, compiled_schema, source_iri, base)?;
        // trace!("Collected shape labels for root schema {source_iri}: {local_shapes} shapes");

        // Phase 2: compile shape expressions in the order they were collected
        // (imports bottom-up, then root).
        for (ast, src) in imported_asts.iter() {
            self.collect_shape_exprs(ast, compiled_schema, src, &schema_ast.base())?;
        }
        self.collect_shape_exprs(schema_ast, compiled_schema, source_iri, &schema_ast.base())?;
        compiled_schema.set_local_shapes_counter(local_shapes);
        compiled_schema.set_imported_schemas(visited);
        compiled_schema.increment_total_shapes(local_shapes);
        compiled_schema.build_inheritance_graph();
        compiled_schema.build_dependency_graph();
        let cycles = compiled_schema.extends_cycles();
        if !cycles.is_empty() {
            let cycles = cycles
                .iter()
                .map(|cycle| compiled_schema.show_shapes(cycle))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(Box::new(SchemaIRError::ExtendsCycle { cycles }));
        }
        if let Some(idx) = compiled_schema.extends_too_much(MAX_EXTENDED) {
            return Err(Box::new(SchemaIRError::ExtendsTooMuch {
                shape: compiled_schema.show_idx(&idx),
                most: MAX_EXTENDED,
            }));
        }
        Ok(())
    }

    fn collect_imports_labels(
        &mut self,
        schema_ast: &SchemaAST,
        source_iri: &IriS,
        compiled_schema: &mut SchemaIR,
        visited_sources: &mut Vec<IriS>,
        base: &Option<IriS>,
        imported_asts: &mut Vec<(SchemaAST, IriS)>,
        external_resolvers: &ExternalShapeResolverRegistry,
    ) -> CResult<()> {
        let imports = schema_ast
            .imports_resolved(base)
            .map_err(|e| Box::new(SchemaIRError::ImportIriError { error: e.to_string() }))?;
        for import_iri in imports {
            trace!("Import IRI resolved to {import_iri}");
            if !visited_sources.contains(&import_iri) {
                visited_sources.push(import_iri.clone());
                // For imported schemas, the base for dereferencing is the source IRI of the importer.
                let imported_schema = self.resolve_method.imported(&import_iri, Some(source_iri))?;
                // Apply the external-resolver registry so EXTERNAL decls inside imported schemas are
                // substituted before their labels are registered.
                let imported_schema = external_resolvers.rewrite_ast(imported_schema);

                // TODO: Maybe append imported semantic actions to the importer's registry instead of rejecting the schema if it declares start actions?
                // This would allow more modularity and reuse of semantic actions across schemas,
                // at the cost of making it less clear where a given start action is declared.
                /* I removed the following line because I didn't find in the spec any explicit prohibition of start actions in imported schemas, and it was causing problems for some of my test cases. If this turns out to be a problem, we can always add it back in later.
                if imported_schema.start_actions().is_some() {
                    return Err(Box::new(SchemaIRError::ImportIriError {
                        error: format!("Imported schema {import_iri} declares startActs (disallowed by ShEx spec)"),
                    }));
                }*/

                // Nested imports must resolve relative to the imported schema's URL (RFC 3986).
                let nested_base = Some(import_iri.clone());
                with_stack(|| {
                    self.collect_imports_labels(
                        &imported_schema,
                        &import_iri,
                        compiled_schema,
                        visited_sources,
                        &nested_base,
                        imported_asts,
                        external_resolvers,
                    )
                })?;
                // Register labels of this imported schema. Per spec, the imported schema's
                // `start` is ignored — only shape declarations contribute.
                self.collect_imported_shape_labels(&imported_schema, compiled_schema, &import_iri)?;
                imported_asts.push((imported_schema, import_iri));
            }
        }
        Ok(())
    }

    fn collect_imported_shape_labels(
        &mut self,
        schema_ast: &SchemaAST,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
    ) -> CResult<usize> {
        let mut shape_labels_counter = 0;
        if let Some(shape_decls) = &schema_ast.shapes() {
            for shape_decl in shape_decls {
                let label = self.shape_expr_label_to_shape_label(&shape_decl.id)?;
                let idx = compiled_schema.add_shape(label, ShapeExpr::Empty, source_iri);
                if shape_decl.is_abstract {
                    compiled_schema.add_abstract_shape(idx);
                }
                self.shape_decls_counter += 1;
                shape_labels_counter += 1;
            }
        }
        Ok(shape_labels_counter)
    }

    pub fn collect_shape_labels(
        &mut self,
        schema_ast: &SchemaAST,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<usize> {
        let mut shape_labels_counter = 0;
        match &schema_ast.shapes() {
            None => {},
            Some(shape_decls) => {
                for shape_decl in shape_decls {
                    let label = self.shape_expr_label_to_shape_label(&shape_decl.id)?;
                    // trace!("Collecting shape label for {label}");
                    let idx = compiled_schema.add_shape(label, ShapeExpr::Empty, source_iri);
                    if shape_decl.is_abstract {
                        compiled_schema.add_abstract_shape(idx);
                    }
                    self.shape_decls_counter += 1;
                    shape_labels_counter += 1;
                }
            },
        }
        if let Some(shape_expr_start) = &schema_ast.start() {
            let start_label = ShapeLabel::Start;
            let idx = compiled_schema.add_shape(start_label.clone(), ShapeExpr::Empty, source_iri);
            let start_compiled =
                self.compile_declared_expr(shape_expr_start, &idx, compiled_schema, source_iri, base)?;
            compiled_schema.replace_shape(&idx, start_compiled);
            self.shape_decls_counter += 1;
            shape_labels_counter += 1;
        }
        Ok(shape_labels_counter)
    }

    pub fn collect_shape_exprs(
        &mut self,
        schema_ast: &SchemaAST,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<()> {
        match &schema_ast.shapes() {
            None => Ok(()),
            Some(sds) => {
                for sd in sds {
                    let idx = self.get_shape_label_idx(&sd.id, compiled_schema)?;
                    let se = self.compile_shape_decl(sd, &idx, compiled_schema, source_iri, base)?;
                    compiled_schema.replace_shape(&idx, se)
                }
                Ok(())
            },
        }
    }

    fn shape_expr_label_to_shape_label(&self, id: &ShapeExprLabel) -> CResult<ShapeLabel> {
        // trace!("Converting shape expression label {id} to shape label");
        match id {
            ShapeExprLabel::IriRef { value } => {
                let shape_label = iri_ref_2_shape_label(value)?;
                Ok(shape_label)
            },
            ShapeExprLabel::BNode { value } => Ok(ShapeLabel::BNode(value.clone())),
            ShapeExprLabel::Start => Ok(ShapeLabel::Start),
        }
    }

    fn get_shape_label_idx(&self, id: &ShapeExprLabel, compiled_schema: &mut SchemaIR) -> CResult<ShapeLabelIdx> {
        let label = self.shape_expr_label_to_shape_label(id)?;
        compiled_schema.get_shape_label_idx(&label)
    }

    fn compile_shape_decl(
        &mut self,
        sd: &ast::ShapeDecl,
        idx: &ShapeLabelIdx,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<ShapeExpr> {
        let se = self.compile_declared_expr(&sd.shape_expr, idx, compiled_schema, source_iri, base)?;
        Ok(se)
    }

    fn compile_declared_expr(
        &mut self,
        se: &ASTShapeExpr,
        idx: &ShapeLabelIdx,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<ShapeExpr> {
        self.anonymous_shapes.clear();
        self.compile_shape_expr(se, idx, compiled_schema, source_iri, base)
    }

    /// Compiles something that is one level deeper in the schema.
    fn one_level<T>(&mut self, compile: impl FnOnce(&mut Self) -> CResult<T>) -> CResult<T> {
        self.count_included(1)?;
        if self.levels == MAX_LEVELS {
            return Err(Box::new(SchemaIRError::TooManyLevels { levels: MAX_LEVELS }));
        }
        self.levels += 1;
        let compiled = with_stack(|| compile(self));
        self.levels -= 1;
        compiled
    }

    /// Counts parts of the schema if they are there once more because of an inclusion.
    fn count_included(&mut self, parts: usize) -> CResult<()> {
        if self.inclusions > 0 {
            self.included += parts;
            if self.included > MAX_INCLUDED {
                return Err(Box::new(SchemaIRError::TooManyInclusions { parts: MAX_INCLUDED }));
            }
        }
        Ok(())
    }

    fn ref2idx(&self, sref: &ShapeExprLabel, compiled_schema: &mut SchemaIR) -> CResult<ShapeLabelIdx> {
        let idx = self.get_shape_label_idx(sref, compiled_schema)?;
        Ok(idx)
    }

    fn compile_shape_expr(
        &mut self,
        se: &ASTShapeExpr,
        idx: &ShapeLabelIdx,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<ShapeExpr> {
        self.one_level(|this| this.compile_one_shape_expr(se, idx, compiled_schema, source_iri, base))
    }

    fn compile_one_shape_expr(
        &mut self,
        se: &ASTShapeExpr,
        idx: &ShapeLabelIdx,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<ShapeExpr> {
        // trace!("Compiling shape expression {se:?} with index {idx} in schema {source_iri}");
        let result: ShapeExpr = match se {
            ASTShapeExpr::Ref(se_ref) => {
                // let label = self.shape_expr_label_to_shape_label(se_ref)?;
                // trace!("Compiling ShapeRef with label {label}");
                let new_idx = self.ref2idx(se_ref, compiled_schema)?;
                let se: ShapeExpr = ShapeExpr::Ref { idx: new_idx };
                Ok::<ShapeExpr, SchemaIRError>(se)
            },
            ASTShapeExpr::ShapeOr { shape_exprs: ses } => {
                let mut cnv = Vec::new();
                for (index, sew) in ses.iter().enumerate() {
                    let internal_idx = compiled_schema.new_index(source_iri);
                    compiled_schema.set_location(&internal_idx, ShapeExprLocation::Operand { parent: *idx, index });
                    let se = self.compile_shape_expr(&sew.se, &internal_idx, compiled_schema, source_iri, base)?;
                    compiled_schema.replace_shape(&internal_idx, se.clone());
                    cnv.push(internal_idx);
                }
                let result = ShapeExpr::ShapeOr { exprs: cnv };
                compiled_schema.replace_shape(idx, result.clone());
                Ok(result)
            },
            ASTShapeExpr::ShapeAnd { shape_exprs: ses } => {
                let mut cnv = Vec::new();
                for (index, sew) in ses.iter().enumerate() {
                    let internal_idx = compiled_schema.new_index(source_iri);
                    compiled_schema.set_location(&internal_idx, ShapeExprLocation::Operand { parent: *idx, index });
                    let se = self.compile_shape_expr(&sew.se, &internal_idx, compiled_schema, source_iri, base)?;
                    compiled_schema.replace_shape(&internal_idx, se.clone());
                    cnv.push(internal_idx);
                }
                let result = ShapeExpr::ShapeAnd { exprs: cnv };
                compiled_schema.replace_shape(idx, result.clone());
                Ok(result)
            },
            ASTShapeExpr::ShapeNot { shape_expr: sew } => {
                let internal_idx = compiled_schema.new_index(source_iri);
                compiled_schema.set_location(&internal_idx, ShapeExprLocation::Negated { parent: *idx });
                let se = self.compile_shape_expr(&sew.se, &internal_idx, compiled_schema, source_iri, base)?;
                compiled_schema.replace_shape(&internal_idx, se.clone());
                let not_se = ShapeExpr::ShapeNot { expr: internal_idx };
                compiled_schema.replace_shape(idx, not_se.clone());
                Ok(not_se)
            },
            ASTShapeExpr::Shape(shape) => {
                let new_extra = self.cnv_extra(&shape.extra, compiled_schema.prefixes())?;
                let mut rbe_table: Expr = RbeTable::new();
                rbe_table.set_owner(*idx);
                if let Some(tew) = &shape.expression {
                    let rbe = self.triple_expr2rbe(&tew.te, compiled_schema, &mut rbe_table, source_iri, base)?;
                    rbe_table.with_rbe(rbe);
                }
                self.add_group_sem_acts(&shape.sem_acts, Component::new(), true, compiled_schema, &mut rbe_table)?;
                let preds = rbe_table.keys().cloned().collect();
                let extends = shape
                    .extends()
                    .iter()
                    .map(|s| self.ref2idx(s, compiled_schema))
                    .collect::<CResult<Vec<_>>>()?;

                let sem_acts = self.cnv_sem_actions(&shape.sem_acts, compiled_schema.prefixes())?;

                let shape = Shape::new(
                    Self::cnv_closed(&shape.closed),
                    new_extra,
                    rbe_table,
                    sem_acts,
                    Self::cnv_annotations(&shape.annotations),
                    preds,
                    extends,
                );
                Ok(ShapeExpr::Shape(Box::new(shape)))
            },
            ASTShapeExpr::NodeConstraint(nc) => {
                let (cond, display) = self.cnv_node_constraint_with_sem_acts(nc, compiled_schema.prefixes(), base)?;
                let node_constraint = NodeConstraint::new(nc.clone(), cond, display);
                Ok(ShapeExpr::NodeConstraint(Box::new(node_constraint)))
            },
            ASTShapeExpr::External => Ok(ShapeExpr::External {}),
        }?;
        // trace!("Result of compilation: {result}");
        Ok(result)
    }

    fn cnv_node_constraint(
        &self,
        nk: &Option<ast::NodeKind>,
        dt: &Option<IriRef>,
        xs_facet: &Option<Vec<ASTXsFacet>>,
        values: &Option<Vec<ASTValueSetValue>>,
        prefixmap: &PrefixMap,
        base: &Option<IriS>,
    ) -> CResult<(Cond, String)> {
        let maybe_value_set = match values {
            Some(vs) => {
                let value_set = create_value_set(vs, prefixmap)?;
                Some(value_set)
            },
            None => None,
        };
        node_constraint2match_cond(nk, dt, xs_facet, &maybe_value_set, prefixmap, base)
    }

    /// Compiles a node constraint and appends its semantic actions (if any)
    /// as extra conditions, so they run only after the node constraint's own
    /// checks have succeeded.
    fn cnv_node_constraint_with_sem_acts(
        &mut self,
        nc: &ast::NodeConstraint,
        prefixmap: &PrefixMap,
        base: &Option<IriS>,
    ) -> CResult<(Cond, String)> {
        let values = nc.values();
        self.count_included(values.as_ref().map_or(0, Vec::len))?;
        let (cond, display) = self.cnv_node_constraint(
            &nc.node_kind(),
            &nc.datatype(),
            &nc.xs_facet(),
            &values,
            prefixmap,
            base,
        )?;
        let actions = self.cnv_sem_actions(&nc.sem_acts(), prefixmap)?;
        if actions.is_empty() {
            return Ok((cond, display));
        }
        let mut conds = vec![cond];
        conds.extend(self.sem_acts_to_conds(actions)?);
        Ok((MatchCond::And(conds), display))
    }

    fn cnv_closed(closed: &Option<bool>) -> bool {
        match closed {
            None => false,
            Some(closed) => *closed,
        }
    }

    fn cnv_extra(&self, extra: &Option<Vec<IriRef>>, prefixmap: &PrefixMap) -> CResult<Vec<Pred>> {
        if let Some(extra) = extra {
            let mut vs = Vec::new();
            for iri in extra {
                let nm = cnv_iri_ref(iri, prefixmap)?;
                vs.push(Pred::new(nm, true));
            }
            Ok(vs)
        } else {
            Ok(Vec::new())
        }
    }

    fn cnv_annotations(annotations: &Option<Vec<ast::Annotation>>) -> Vec<Annotation> {
        if let Some(_anns) = annotations {
            // TODO
            Vec::new()
        } else {
            Vec::new()
        }
    }

    fn triple_expr2rbe(
        &mut self,
        triple_expr: &ASTTripleExpr,
        compiled_schema: &mut SchemaIR,
        current_table: &mut RbeTable<Pred, Node, ShapeLabelIdx, SemanticActionContext, CondKind>,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<RbeStruct<Component>> {
        let mut visited_refs = HashSet::new();
        self.triple_expr2rbe_with_refs(
            triple_expr,
            compiled_schema,
            current_table,
            source_iri,
            &mut visited_refs,
            base,
            true,
        )
    }

    /// Adds the semantic actions of the group that was compiled to the components from `first` on, which
    /// run when the whole group has matched. `always` as in [`RbeTable::add_group`].
    fn add_group_sem_acts(
        &self,
        sem_acts: &Option<Vec<ast::SemAct>>,
        first: Component,
        always: bool,
        compiled_schema: &SchemaIR,
        current_table: &mut Expr,
    ) -> CResult<()> {
        let actions = self.cnv_sem_actions(sem_acts, compiled_schema.prefixes())?;
        if !actions.is_empty() {
            current_table.add_group(first, always, self.sem_acts_to_conds(actions)?);
        }
        Ok(())
    }

    /// `always` says that every match has a part for `triple_expr`: it is no alternative of a `OneOf`, and
    /// no group around it can be left out.
    fn triple_expr2rbe_with_refs(
        &mut self,
        triple_expr: &ASTTripleExpr,
        compiled_schema: &mut SchemaIR,
        current_table: &mut RbeTable<Pred, Node, ShapeLabelIdx, SemanticActionContext, CondKind>,
        source_iri: &IriS,
        visited_refs: &mut HashSet<ASTTripleExprLabel>,
        base: &Option<IriS>,
        always: bool,
    ) -> CResult<RbeStruct<Component>> {
        self.one_level(|this| {
            this.one_triple_expr2rbe(
                triple_expr,
                compiled_schema,
                current_table,
                source_iri,
                visited_refs,
                base,
                always,
            )
        })
    }

    fn one_triple_expr2rbe(
        &mut self,
        triple_expr: &ASTTripleExpr,
        compiled_schema: &mut SchemaIR,
        current_table: &mut RbeTable<Pred, Node, ShapeLabelIdx, SemanticActionContext, CondKind>,
        source_iri: &IriS,
        visited_refs: &mut HashSet<ASTTripleExprLabel>,
        base: &Option<IriS>,
        always: bool,
    ) -> CResult<RbeStruct<Component>> {
        match triple_expr {
            ASTTripleExpr::EachOf {
                expressions,
                min,
                max,
                sem_acts,
                ..
            } => {
                let first = current_table.next_component();
                let card = self.cnv_min_max(min, max)?;
                let mut cs = Vec::new();
                for e in expressions {
                    let c = self.triple_expr2rbe_with_refs(
                        &e.te,
                        compiled_schema,
                        current_table,
                        source_iri,
                        visited_refs,
                        base,
                        always && card.min.value > 0,
                    )?;
                    cs.push(c)
                }
                self.add_group_sem_acts(sem_acts, first, always, compiled_schema, current_table)?;
                Ok(Self::mk_card_group(RbeStruct::and(cs), card))
            },
            ASTTripleExpr::OneOf {
                expressions,
                min,
                max,
                sem_acts,
                ..
            } => {
                let first = current_table.next_component();
                let mut cs = Vec::new();
                for e in expressions {
                    let c = self.triple_expr2rbe_with_refs(
                        &e.te,
                        compiled_schema,
                        current_table,
                        source_iri,
                        visited_refs,
                        base,
                        false,
                    )?;
                    cs.push(c)
                }
                let card = self.cnv_min_max(min, max)?;
                self.add_group_sem_acts(sem_acts, first, always, compiled_schema, current_table)?;
                Ok(Self::mk_card_group(RbeStruct::or(cs), card))
            },
            ASTTripleExpr::TripleConstraint {
                id,
                inverse,
                predicate,
                value_expr,
                min,
                max,
                sem_acts,
                ..
            } => {
                let min = self.cnv_min(min)?;
                let max = self.cnv_max(max)?;
                let iri = Self::cnv_predicate(predicate, inverse)?;
                let actions = self.cnv_sem_actions(sem_acts, compiled_schema.prefixes())?;
                // Where an anonymous value expression is: in the component about to be added.
                let location = current_table.owner().map(|shape| ShapeExprLocation::ValueExpr {
                    shape: *shape,
                    component: current_table.next_component(),
                });
                let cond =
                    self.value_expr2match_cond(value_expr, actions, location, compiled_schema, source_iri, base)?;
                let component = current_table.add_component(iri, &cond);
                // A labelled triple constraint is named by its label, `$label`.
                if let (
                    Some(ASTTripleExprLabel::IriRef {
                        value: IriRef::Iri(label),
                    }),
                    Some(owner),
                ) = (id, current_table.owner())
                {
                    compiled_schema.add_triple_expr_label(owner, component, label.clone());
                }
                Ok(RbeStruct::symbol(component, min.value, max))
            },
            ASTTripleExpr::Ref(r) => {
                if !visited_refs.insert(r.clone()) {
                    return Err(Box::new(SchemaIRError::Internal {
                        msg: format!("Cyclic TripleExprRef detected while compiling: {r}"),
                    }));
                }
                let referenced = self.triple_expr_labels.get(r).cloned().ok_or_else(|| {
                    Box::new(SchemaIRError::Internal {
                        msg: format!("TripleExprRef not found in schema imports closure: {r}"),
                    })
                })?;
                self.inclusions += 1;
                let rbe = self.triple_expr2rbe_with_refs(
                    &referenced,
                    compiled_schema,
                    current_table,
                    source_iri,
                    visited_refs,
                    base,
                    always,
                );
                self.inclusions -= 1;
                visited_refs.remove(r);
                rbe
            },
        }
    }

    fn cnv_sem_actions(&self, sem_acts: &Option<Vec<ast::SemAct>>, prefixmap: &PrefixMap) -> CResult<Vec<SemAct>> {
        if let Some(actions) = sem_acts {
            actions.iter().map(|a| self.cnv_sem_action(a, prefixmap)).collect()
        } else {
            Ok(Vec::new())
        }
    }

    fn cnv_sem_action(&self, sem_act: &ast::SemAct, prefixmap: &PrefixMap) -> CResult<SemAct> {
        let iri_s = cnv_iri_ref(&sem_act.name(), prefixmap)?;
        Ok(SemAct::new(iri_s, sem_act.code()))
    }

    fn cnv_predicate(predicate: &IriRef, inverse: &Option<bool>) -> CResult<Pred> {
        let is_direct = match inverse {
            None => true,
            Some(inverse) => !inverse,
        };
        match predicate {
            IriRef::Iri(iri) => Ok(Pred::new(iri.clone(), is_direct)),
            IriRef::Prefixed { prefix, local } => Err(Box::new(SchemaIRError::Internal {
                msg: format!("Cannot convert prefixed {prefix}:{local} to predicate without context"),
            })),
        }
    }

    fn cnv_min_max(&self, min: &Option<i32>, max: &Option<i32>) -> CResult<Cardinality> {
        let min = self.cnv_min(min)?;
        let max = self.cnv_max(max)?;
        Ok(Cardinality::from(min, max))
    }

    fn mk_card_group(rbe: RbeStruct<Component>, card: Cardinality) -> RbeStruct<Component> {
        match &card {
            c if c.is_1_1() => rbe,
            c if c.is_star() => RbeStruct::star(rbe),
            c if c.is_plus() => RbeStruct::plus(rbe),
            _c => RbeStruct::repeat(rbe, card.min.value, card.max.clone()),
        }
    }

    fn cnv_min(&self, min: &Option<i32>) -> CResult<Min> {
        match min {
            Some(min) if *min < 0 => Err(Box::new(SchemaIRError::MinLessZero { min: *min })),
            Some(min) => Ok(Min::from(*min)),
            None => Ok(Min::from(1)),
        }
    }

    fn cnv_max(&self, max: &Option<i32>) -> CResult<Max> {
        match *max {
            Some(-1) => Ok(Max::Unbounded),
            Some(max) if max < -1 => Err(Box::new(SchemaIRError::MaxIncorrect { max })),
            Some(max) => Ok(Max::from(max)),
            None => Ok(Max::from(1)),
        }
    }

    fn value_expr2match_cond(
        &mut self,
        value_expr: &Option<Box<ASTShapeExpr>>,
        actions: Vec<SemAct>,
        location: Option<ShapeExprLocation>,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<Cond> {
        let mut sem_actions_conds = self.sem_acts_to_conds(actions)?;
        let cond = match value_expr.as_deref() {
            None => MatchCond::single(SingleCond::new().with_name(".").with_kind(CondKind::Any)),
            Some(ASTShapeExpr::NodeConstraint(nc)) => {
                self.cnv_node_constraint_with_sem_acts(nc, compiled_schema.prefixes(), base)?
                    .0
            },
            Some(ASTShapeExpr::Ref(sref)) => mk_cond_ref(self.ref2idx(sref, compiled_schema)?),
            Some(se) => mk_cond_ref(self.compile_anonymous_shape(se, location, compiled_schema, source_iri, base)?),
        };
        if sem_actions_conds.is_empty() {
            Ok(cond)
        } else {
            sem_actions_conds.push(cond);
            Ok(MatchCond::and(sem_actions_conds))
        }
    }

    /// The index of a shape expression without a label that is the value expression at `location`.
    fn compile_anonymous_shape(
        &mut self,
        se: &ASTShapeExpr,
        location: Option<ShapeExprLocation>,
        compiled_schema: &mut SchemaIR,
        source_iri: &IriS,
        base: &Option<IriS>,
    ) -> CResult<ShapeLabelIdx> {
        // A shape inside of a labelled expression can include that expression: `$<e> <p> { &<e> }`.
        // Then it refers to itself, and its index has to be there before its parts.
        let address = std::ptr::from_ref(se) as usize;
        if let Some(idx) = self.anonymous_shapes.get(&address) {
            return Ok(*idx);
        }
        let idx = compiled_schema.new_index(source_iri);
        self.anonymous_shapes.insert(address, idx);
        if let Some(location) = location {
            compiled_schema.set_location(&idx, location);
        }
        let compiled = self.compile_shape_expr(se, &idx, compiled_schema, source_iri, base)?;
        compiled_schema.replace_shape(&idx, compiled);
        Ok(idx)
    }

    fn collect_triple_expr_labels_schema(&mut self, schema_ast: &SchemaAST) -> CResult<()> {
        if let Some(start) = schema_ast.start() {
            self.collect_triple_expr_labels_shape_expr(&start)?;
        }
        if let Some(shape_decls) = schema_ast.shapes() {
            for shape_decl in shape_decls {
                self.collect_triple_expr_labels_shape_expr(&shape_decl.shape_expr)?;
            }
        }
        Ok(())
    }

    fn collect_triple_expr_labels_shape_expr(&mut self, shape_expr: &ASTShapeExpr) -> CResult<()> {
        match shape_expr {
            ASTShapeExpr::ShapeOr { shape_exprs } | ASTShapeExpr::ShapeAnd { shape_exprs } => {
                for sew in shape_exprs {
                    self.collect_triple_expr_labels_shape_expr(&sew.se)?;
                }
                Ok(())
            },
            ASTShapeExpr::ShapeNot { shape_expr } => self.collect_triple_expr_labels_shape_expr(&shape_expr.se),
            ASTShapeExpr::Shape(shape) => {
                if let Some(tew) = &shape.expression {
                    self.collect_triple_expr_labels_triple_expr(&tew.te)?;
                }
                Ok(())
            },
            ASTShapeExpr::NodeConstraint(_) | ASTShapeExpr::External | ASTShapeExpr::Ref(_) => Ok(()),
        }
    }

    fn collect_triple_expr_labels_triple_expr(&mut self, triple_expr: &ASTTripleExpr) -> CResult<()> {
        match triple_expr {
            ASTTripleExpr::EachOf { id, expressions, .. } | ASTTripleExpr::OneOf { id, expressions, .. } => {
                self.register_triple_expr_label(id, triple_expr)?;
                for tew in expressions {
                    self.collect_triple_expr_labels_triple_expr(&tew.te)?;
                }
                Ok(())
            },
            ASTTripleExpr::TripleConstraint { id, value_expr, .. } => {
                self.register_triple_expr_label(id, triple_expr)?;
                if let Some(se) = value_expr {
                    self.collect_triple_expr_labels_shape_expr(se)?;
                }
                Ok(())
            },
            ASTTripleExpr::Ref(_) => Ok(()),
        }
    }

    fn register_triple_expr_label(
        &mut self,
        maybe_label: &Option<ASTTripleExprLabel>,
        triple_expr: &ASTTripleExpr,
    ) -> CResult<()> {
        if let Some(label) = maybe_label {
            if self.triple_expr_labels.contains_key(label) {
                return Err(Box::new(SchemaIRError::DuplicatedTripleExprLabel {
                    label: Box::new(label.clone()),
                }));
            }
            self.triple_expr_labels
                .insert(label.clone(), Arc::new(triple_expr.clone()));
        }
        Ok(())
    }

    fn sem_acts_to_conds(&self, actions: Vec<SemAct>) -> CResult<Vec<Cond>> {
        actions
            .iter()
            .map(|a| {
                self.semantic_actions_registry
                    .find_code(a.name())
                    .map_err(|e| Box::new(SchemaIRError::SemanticActionError { error: e.to_string() }))?;
                Ok(mk_cond_sem_act(a.name().clone(), a.code().cloned()))
            })
            .collect::<Result<Vec<_>, Box<SchemaIRError>>>()
    }
}

fn node_constraint2match_cond(
    node_kind: &Option<ast::NodeKind>,
    datatype: &Option<IriRef>,
    xs_facet: &Option<Vec<ASTXsFacet>>,
    values: &Option<ValueSet>,
    prefixmap: &PrefixMap,
    base: &Option<IriS>,
) -> CResult<(Cond, String)> {
    let c1: Option<(Cond, String)> = node_kind.as_ref().map(node_kind2match_cond);
    let c2 = datatype
        .as_ref()
        .map(|dt| datatype2match_cond(dt, prefixmap))
        .transpose()?;
    let c3 = xs_facet.as_ref().map(|xsd| xs_facets2match_cond(xsd, base));
    let c4 = values.as_ref().map(|vs| valueset2match_cond(vs.clone(), prefixmap));
    let os = vec![c1, c2, c3, c4];
    Ok(options2match_cond(os))
}

fn node_kind2match_cond(nodekind: &ast::NodeKind) -> (Cond, String) {
    (mk_cond_nodekind(nodekind.clone()), format!("nodekind({nodekind})"))
}

fn datatype2match_cond(datatype: &IriRef, prefixmap: &PrefixMap) -> CResult<(Cond, String)> {
    let iri = cnv_iri_ref(datatype, prefixmap)?;
    let cond = mk_cond_datatype(&iri, prefixmap);
    let str = cond.to_string();
    Ok((cond, str))
}

fn xs_facets2match_cond(xs_facets: &Vec<ASTXsFacet>, base: &Option<IriS>) -> (Cond, String) {
    let mut conds = Vec::new();
    for xs_facet in xs_facets {
        conds.push(xs_facet2match_cond(xs_facet, base))
    }
    (MatchCond::And(conds), format!("xs_facets({xs_facets:?})"))
}

fn xs_facet2match_cond(xs_facet: &ASTXsFacet, base: &Option<IriS>) -> Cond {
    match xs_facet {
        ASTXsFacet::StringFacet(sf) => string_facet_to_match_cond(sf, base),
        ASTXsFacet::NumericFacet(nf) => numeric_facet_to_match_cond(nf),
    }
}

fn string_facet_to_match_cond(sf: &ast::StringFacet, base: &Option<IriS>) -> Cond {
    match sf {
        ast::StringFacet::Length(len) => mk_cond_length(*len),
        ast::StringFacet::MinLength(len) => mk_cond_min_length(*len),
        ast::StringFacet::MaxLength(len) => mk_cond_max_length(*len),
        ast::StringFacet::Pattern(pat) => mk_cond_pattern(pat.regex(), pat.flags(), base),
    }
}

fn numeric_facet_to_match_cond(nf: &ast::NumericFacet) -> Cond {
    match nf {
        ast::NumericFacet::MinInclusive(min) => mk_cond_min_inclusive(min.clone()),
        ast::NumericFacet::MinExclusive(min) => mk_cond_min_exclusive(min.clone()),
        ast::NumericFacet::MaxInclusive(max) => mk_cond_max_inclusive(max.clone()),
        ast::NumericFacet::MaxExclusive(max) => mk_cond_max_exclusive(max.clone()),
        ast::NumericFacet::TotalDigits(td) => mk_cond_total_digits(*td),
        ast::NumericFacet::FractionDigits(fd) => mk_cond_fraction_digits(*fd),
    }
}

fn valueset2match_cond(vs: ValueSet, prefixmap: &PrefixMap) -> (Cond, String) {
    (
        mk_cond_value_set(vs.clone(), prefixmap),
        format!(
            "[{}]",
            vs.values()
                .iter()
                .map(|v| v.show_qualified(prefixmap))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )
}

fn options2match_cond<T: IntoIterator<Item = Option<(Cond, String)>>>(os: T) -> (Cond, String) {
    let vec: Vec<(Cond, String)> = os.into_iter().flatten().collect();
    match &vec[..] {
        [] => (MatchCond::empty(), ".".to_owned()),
        [(c, s)] => (c.clone(), s.clone()),
        _ => (
            MatchCond::And(vec.iter().map(|(c, _)| c.clone()).collect()),
            vec.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>().join(" AND "),
        ),
    }
}

fn mk_cond_ref(idx: ShapeLabelIdx) -> Cond {
    MatchCond::ref_(idx)
}

fn mk_cond_sem_act(name: IriS, code: Option<String>) -> Cond {
    let display = name.as_str().to_owned();
    MatchCond::single(
        SingleCond::new()
            .with_name(display.as_str())
            .with_kind(CondKind::SemAct { name, code }),
    )
}

fn mk_cond_datatype(datatype: &IriS, prefixmap: &PrefixMap) -> Cond {
    let qualified = prefixmap.qualify(datatype).to_string();
    MatchCond::single(
        SingleCond::new()
            .with_name(qualified.as_str())
            .with_kind(CondKind::Datatype {
                iri: datatype.clone(),
                qualified,
            }),
    )
}

fn mk_cond_length(len: usize) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("length({len})").as_str())
            .with_kind(CondKind::Length(len)),
    )
}

fn mk_cond_min_inclusive(min: NumericLiteral) -> Cond {
    let name = format!("minInclusive({min})");
    MatchCond::single(
        SingleCond::new()
            .with_name(name.as_str())
            .with_kind(CondKind::MinInclusive(min)),
    )
}

fn mk_cond_min_exclusive(min: NumericLiteral) -> Cond {
    let name = format!("minExclusive({min})");
    MatchCond::single(
        SingleCond::new()
            .with_name(name.as_str())
            .with_kind(CondKind::MinExclusive(min)),
    )
}

fn mk_cond_total_digits(total: usize) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("totalDigits({total})").as_str())
            .with_kind(CondKind::TotalDigits(total)),
    )
}

fn mk_cond_fraction_digits(total: usize) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("fractionDigits({total})").as_str())
            .with_kind(CondKind::FractionDigits(total)),
    )
}

fn mk_cond_max_exclusive(max: NumericLiteral) -> Cond {
    let name = format!("maxExclusive({max})");
    MatchCond::single(
        SingleCond::new()
            .with_name(name.as_str())
            .with_kind(CondKind::MaxExclusive(max)),
    )
}

fn mk_cond_max_inclusive(max: NumericLiteral) -> Cond {
    let name = format!("maxInclusive({max})");
    MatchCond::single(
        SingleCond::new()
            .with_name(name.as_str())
            .with_kind(CondKind::MaxInclusive(max)),
    )
}

fn mk_cond_min_length(len: usize) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("minLength({len})").as_str())
            .with_kind(CondKind::MinLength(len)),
    )
}

fn mk_cond_max_length(len: usize) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("maxLength({len})").as_str())
            .with_kind(CondKind::MaxLength(len)),
    )
}

fn mk_cond_nodekind(nodekind: ast::NodeKind) -> Cond {
    MatchCond::single(
        SingleCond::new()
            .with_name(format!("nodekind({nodekind})").as_str())
            .with_kind(CondKind::NodeKind(nodekind)),
    )
}

fn mk_cond_pattern(regex: &str, flags: Option<&str>, base: &Option<IriS>) -> Cond {
    let name = format!("/{regex}/{}", flags.unwrap_or(""));
    MatchCond::single(SingleCond::new().with_name(name.as_str()).with_kind(CondKind::Pattern {
        regex: regex.to_owned(),
        flags: flags.map(ToOwned::to_owned),
        base: base.clone(),
    }))
}

fn iri_ref_2_shape_label(id: &IriRef) -> CResult<ShapeLabel> {
    match id {
        IriRef::Iri(iri) => Ok(ShapeLabel::Iri(iri.clone())),
        IriRef::Prefixed { prefix, local } => Err(Box::new(SchemaIRError::IriRef2ShapeLabelError {
            prefix: prefix.clone(),
            local: local.clone(),
        })),
    }
}

fn mk_cond_value_set(value_set: ValueSet, prefixmap: &PrefixMap) -> Cond {
    let qualified = value_set.show_qualified(prefixmap);
    MatchCond::single(SingleCond::new().with_name(&qualified).with_kind(CondKind::ValueSet {
        vs: value_set,
        qualified,
    }))
}

fn create_value_set(values: &Vec<ASTValueSetValue>, prefixmap: &PrefixMap) -> CResult<ValueSet> {
    let mut vs = ValueSet::new();
    for v in values {
        let cvalue = cnv_value(v, prefixmap)?;
        vs.add_value(cvalue)
    }
    Ok(vs)
}

fn cnv_value(v: &ASTValueSetValue, prefixmap: &PrefixMap) -> CResult<ValueSetValue> {
    match &v {
        ASTValueSetValue::IriStem { stem, .. } => {
            let cnv_stem = cnv_iri_ref(stem, prefixmap)?;
            Ok(ValueSetValue::IriStem { stem: cnv_stem })
        },
        ASTValueSetValue::ObjectValue(ovw) => {
            let ov = cnv_object_value(ovw, prefixmap)?;
            Ok(ValueSetValue::ObjectValue(ov))
        },
        ASTValueSetValue::Language { language_tag, .. } => Ok(ValueSetValue::Language {
            language_tag: language_tag.clone(),
        }),
        ASTValueSetValue::LiteralStem { stem, .. } => Ok(ValueSetValue::LiteralStem { stem: stem.to_string() }),
        ASTValueSetValue::LiteralStemRange { stem, exclusions } => {
            let stem = cnv_string_or_wildcard(stem)?;
            let exclusions = cnv_literal_exclusions(exclusions)?;
            Ok(ValueSetValue::LiteralStemRange { stem, exclusions })
        },
        ASTValueSetValue::IriStemRange { stem, exclusions } => {
            let stem = cnv_iriref_or_wildcard(stem, prefixmap)?;
            let exclusions = cnv_iri_exclusions(exclusions, prefixmap)?;
            Ok(ValueSetValue::IriStemRange { stem, exclusions })
        },
        ASTValueSetValue::LanguageStem { stem } => {
            let stem = cnv_lang_or_wildcard(stem)?;
            Ok(ValueSetValue::LanguageStem { stem })
        },
        ASTValueSetValue::LanguageStemRange { stem, exclusions } => {
            let stem = cnv_lang_or_wildcard(stem)?;
            let exclusions = cnv_lang_exclusions(exclusions)?;
            Ok(ValueSetValue::LanguageStemRange { stem, exclusions })
        },
    }
}

fn cnv_lang_or_wildcard(stem: &ASTLangOrWildcard) -> CResult<IRLangOrWildcard> {
    match stem {
        ASTLangOrWildcard::Lang(s) => Ok(IRLangOrWildcard::Lang(s.clone())),
        ASTLangOrWildcard::AnyLang => Ok(IRLangOrWildcard::AnyLang),
        ASTLangOrWildcard::Wildcard => Ok(IRLangOrWildcard::Wildcard {
            type_: "Lang wildcard".to_owned(),
        }),
    }
}

fn cnv_string_or_wildcard(stem: &ASTStringOrWildcard) -> CResult<IRStringOrWildcard> {
    match stem {
        ASTStringOrWildcard::String(s) => Ok(IRStringOrWildcard::String(s.to_string())),
        ASTStringOrWildcard::Wildcard => Ok(IRStringOrWildcard::Wildcard { type_: "".to_owned() }),
    }
}

fn cnv_iriref_or_wildcard(stem: &ASTIriOrWildcard, prefixmap: &PrefixMap) -> CResult<IRIriOrWildcard> {
    match stem {
        ASTIriOrWildcard::IriRef(iri) => {
            let cnv_iri = cnv_iri_ref(iri, prefixmap)?;
            Ok(IRIriOrWildcard::Iri(cnv_iri))
        },
        ASTIriOrWildcard::Wildcard => Ok(IRIriOrWildcard::Wildcard { type_: "".to_owned() }),
    }
}

/*fn cnv_exclusions(
    exclusions: &Option<Vec<ASTStringOrLiteralStemWrapper>>,
) -> CResult<Option<Vec<IRStringOrLiteralStem>>> {
    match exclusions {
        None => Ok(None),
        Some(exs) => {
            let mut rs = Vec::new();
            for ex in exs {
                let cnv_ex = cnv_string_or_literal_stem(ex)?;
                rs.push(cnv_ex);
            }
            Ok(Some(rs))
        }
    }
}*/

fn cnv_literal_exclusions(exclusions: &Option<Vec<ASTLiteralExclusion>>) -> CResult<Option<Vec<IRLiteralExclusion>>> {
    match exclusions {
        None => Ok(None),
        Some(exs) => {
            let mut rs = Vec::new();
            for ex in exs {
                let cnv_ex = cnv_literal_exclusion(ex)?;
                rs.push(cnv_ex);
            }
            Ok(Some(rs))
        },
    }
}

fn cnv_iri_exclusions(
    exclusions: &Option<Vec<IriExclusion>>,
    prefixmap: &PrefixMap,
) -> CResult<Option<Vec<IRIriExclusion>>> {
    match exclusions {
        None => Ok(None),
        Some(exs) => {
            let mut rs = Vec::new();
            for ex in exs {
                let cnv_ex = cnv_iri_exclusion(ex, prefixmap)?;
                rs.push(cnv_ex);
            }
            Ok(Some(rs))
        },
    }
}

fn cnv_lang_exclusions(exclusions: &Option<Vec<ASTLanguageExclusion>>) -> CResult<Option<Vec<IRLanguageExclusion>>> {
    match exclusions {
        None => Ok(None),
        Some(exs) => {
            let mut rs = Vec::new();
            for ex in exs {
                let cnv_ex = cnv_language_exclusion(ex)?;
                rs.push(cnv_ex);
            }
            Ok(Some(rs))
        },
    }
}

/*
fn cnv_string_or_literal_exclusions(
    exclusions: &Option<Vec<ast::StringOrLiteralExclusion>>,
) -> CResult<Option<Vec<ir::value_set_value::StringOrLiteralExclusion>>> {
    match exclusions {
        None => Ok(None),
        Some(exs) => {
            let mut rs = Vec::new();
            for ex in exs {
                let cnv_ex = cnv_string_or_literal_exclusion(ex)?;
                rs.push(cnv_ex);
            }
            Ok(Some(rs))
        }
    }
}*/

/*
fn cnv_string_or_literalstem(sl: &ASTStringOrLiteralStemWrapper) -> CResult<StringOrLiteralStem> {
    match sl.inner() {
        ast::StringOrLiteralStem::String(s) => Ok(StringOrLiteralStem::String(s.to_string())),
        ast::StringOrLiteralStem::LiteralStem { stem } => Ok(StringOrLiteralStem::LiteralStem {
            stem: stem.to_string(),
        }),
    }
}*/

fn cnv_literal_exclusion(le: &ASTLiteralExclusion) -> CResult<IRLiteralExclusion> {
    match le {
        ASTLiteralExclusion::Literal(s) => Ok(IRLiteralExclusion::Literal(s.to_string())),
        ASTLiteralExclusion::LiteralStem(s) => Ok(IRLiteralExclusion::LiteralStem(s.to_string())),
    }
}

fn cnv_iri_exclusion(le: &IriExclusion, prefixmap: &PrefixMap) -> CResult<IRIriExclusion> {
    match le {
        IriExclusion::Iri(s) => {
            let iri_s = cnv_iri_ref(s, prefixmap)?;
            Ok(IRIriExclusion::Iri(iri_s))
        },
        IriExclusion::IriStem(s) => {
            let iri_s = cnv_iri_ref(s, prefixmap)?;
            Ok(IRIriExclusion::IriStem(iri_s))
        },
    }
}

fn cnv_language_exclusion(le: &ASTLanguageExclusion) -> CResult<IRLanguageExclusion> {
    match le {
        ASTLanguageExclusion::Language(s) => Ok(IRLanguageExclusion::Language(s.clone())),
        ASTLanguageExclusion::LanguageStem(s) => Ok(IRLanguageExclusion::LanguageStem(s.clone())),
    }
}

fn cnv_object_value(ov: &ast::ObjectValue, prefixmap: &PrefixMap) -> CResult<ObjectValue> {
    match ov {
        ast::ObjectValue::IriRef(ir) => {
            let iri = cnv_iri_ref(ir, prefixmap)?;
            Ok(ObjectValue::IriRef(iri))
        },
        ast::ObjectValue::Literal(lit) => Ok(ObjectValue::ObjectLiteral(lit.clone())),
    }
}

fn cnv_iri_ref(iri: &IriRef, prefixmap: &PrefixMap) -> Result<IriS, Box<SchemaIRError>> {
    match iri {
        IriRef::Iri(iri) => Ok(iri.clone()),
        IriRef::Prefixed { prefix, local } => prefixmap.resolve_prefix_local(prefix, local).map_err(|e| {
            Box::new(SchemaIRError::CnvIriRefError {
                prefix: prefix.clone(),
                local: local.clone(),
                error: e.to_string(),
            })
        }),
    }
}

pub fn find_schema_rotating_formats(
    iri: &IriS,
    formats: Vec<ShExFormat>,
    base: Option<&IriS>,
) -> Result<SchemaAST, Box<SchemaIRError>> {
    let mut errors = Vec::new();
    for format in &formats {
        trace!("Trying format {format} for IRI {iri} with base {base:?}");
        match get_schema_from_iri(iri, format, base) {
            Err(e) => {
                errors.push((format.clone(), e));
            },
            Ok(schema) => return Ok(schema),
        }
    }
    Err(Box::new(SchemaIRError::SchemaFromIriRotatingFormats {
        iri: iri.clone(),
        errors,
    }))
}

pub fn get_schema_from_iri(
    iri: &IriS,
    format: &ShExFormat,
    base: Option<&IriS>,
) -> Result<SchemaAST, Box<SchemaIRError>> {
    let candidates = candidates(iri, base, format).map_err(|e| {
        Box::new(SchemaIRError::CandidatesError {
            iri: iri.clone(),
            error: e.to_string(),
        })
    })?;
    match format {
        ShExFormat::ShExC => {
            let content = find_content_from_iris(candidates, base)?;
            let schema = ShExParser::parse(content.as_str(), Some(iri.clone()), iri).map_err(|e| {
                Box::new(SchemaIRError::ShExCError {
                    iri: iri.clone(),
                    error: e.to_string(),
                })
            })?;
            Ok(schema)
        },
        ShExFormat::ShExJ => {
            let content = find_content_from_iris(candidates, base)?;
            let schema = SchemaAST::from_reader(content.as_bytes()).map_err(|e| {
                Box::new(SchemaIRError::ShExJError {
                    iri: iri.clone(),
                    error: e.to_string(),
                })
            })?;
            Ok(schema)
        },
        ShExFormat::RDFFormat(_) => {
            todo!()
        },
    }
}

pub fn candidates(iri: &IriS, base: Option<&IriS>, format: &ShExFormat) -> Result<Vec<IriS>, IriSError> {
    let mut candidates = vec![iri.clone()];
    let extended_iris: Result<Vec<IriS>, IriSError> = format
        .extensions()
        .into_iter()
        .map(|ext| {
            let ext_iri = format!("{}.{ext}", iri.as_str());
            IriS::from_str_base_iri(&ext_iri, base)
        })
        .collect();
    let extended = extended_iris?;
    candidates.extend(extended);
    Ok(candidates)
}

fn find_content_from_iris(iris: Vec<IriS>, base: Option<&IriS>) -> Result<String, Box<SchemaIRError>> {
    find_first_ok(iris, |iri| get_content(iri, base))
        .map_err(|errs| Box::new(SchemaIRError::FindingContentFromIrisError { errors: errs }))
        .map(|(content, _)| content)
}

fn get_content(iri: IriS, base: Option<&IriS>) -> Result<String, SchemaIRError> {
    iri.dereference(base).map_err(|e| SchemaIRError::DereferencingIri {
        iri: iri.clone(),
        error: e.to_string(),
    })
}

/// Applies function `f` to each element of `vec` in order, returning the first `Ok` result
/// along with a vector of all errors encountered before that point.
/// If all applications of `f` result in `Err`, returns a vector of all errors.
fn find_first_ok<A, B, E, F>(vec: Vec<A>, f: F) -> Result<(B, Vec<E>), Vec<E>>
where
    F: Fn(A) -> Result<B, E>,
{
    let mut errors = Vec::new();

    for item in vec {
        match f(item) {
            Ok(b) => return Ok((b, errors)),
            Err(e) => errors.push(e),
        }
    }
    // If we get here, all items resulted in errors
    Err(errors)
}
