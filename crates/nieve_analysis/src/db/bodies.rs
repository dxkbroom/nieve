//! Per-callable bodies and their resolution.

use std::{ops::Range, sync::Arc};

use crate::{
    ast,
    semantic::{
        BodyKey, NodePath, SemanticModel, infer_callable,
        model::{FunctionInfo, Local},
    },
};

use super::{
    Db, FunctionId, ItemId, SourceFile, item_ast, item_tree,
    items::{ItemSpanMap, item_span_map, item_start},
    package_inputs, package_scope,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BodySource {
    file: SourceFile,
    item: ItemId,
    path: NodePath,
}

#[salsa::tracked(returns(copy))]
fn body_source<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<BodySource> {
    let package = function.package(db);
    let scope = &package_scope(db, package).scope;
    let index = function.position(db)?;
    let &path = scope.paths.get(index)?;
    let file = package_inputs(db, package).files[scope.declaration_file(index)];
    let (_, item) = item_tree(db, file).callable_item(path)?;
    Some(BodySource { file, item, path })
}

/// Absolute file offset of the item that owns `function`'s body, for mapping item-relative spans.
pub(crate) fn body_item_start(db: &dyn Db, function: FunctionId<'_>) -> Option<usize> {
    let source = body_source(db, function)?;
    item_start(db, source.file, source.item)
}

#[salsa::tracked(returns(copy))]
fn template_file<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<usize> {
    match body_source(db, function)?.path {
        NodePath::Derived { template_file, .. } => Some(template_file),
        _ => None,
    }
}

/// The source text and item offset used to report VM diagnostics.
pub fn function_run_source<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<(usize, &'db str)> {
    let source = body_source(db, function)?;
    let offset = item_start(db, source.file, source.item)?;
    Some((offset, source.file.text(db)))
}

/// The body syntax of a callable, in coordinates relative to its owning item. Missing when the
/// declaration has no body.
#[salsa::tracked(returns(ref))]
pub fn function_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<ast::Block> {
    let source = body_source(db, function)?;
    if let NodePath::Derived {
        template_file,
        template_impl,
        index,
        ..
    } = source.path
    {
        let file = package_inputs(db, function.package(db)).files[template_file];
        let path = NodePath::TraitFunction {
            implementation: template_impl,
            index,
        };
        let (_, item) = item_tree(db, file).callable_item(path)?;
        return path
            .item_function(item_ast(db, item).as_deref()?)?
            .body
            .clone();
    }
    let item = item_ast(db, source.item).as_deref()?;
    source.path.item_function(item)?.body.clone()
}

fn segmented_to_item_relative(
    spans: &ItemSpanMap,
    base: usize,
    range: &Range<usize>,
) -> Range<usize> {
    let start = spans.absolute(range.start).saturating_sub(base);
    let end = spans.absolute(range.end).saturating_sub(base);
    start..end
}

/// The callable declaration a body resolves against, with signature metadata in item coordinates.
#[salsa::tracked(returns(ref))]
pub(super) fn body_callable<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<FunctionInfo> {
    let (key, _) = body_identity(db, function)?;
    let scoped = package_scope(db, function.package(db));
    let index = scoped.scope.callable_position(key)?;
    let mut info = scoped.scope.callable(index)?.clone();
    stabilize_callable_for_body(db, function, &mut info);
    Some(info)
}

fn stabilize_callable_for_body(db: &dyn Db, function: FunctionId<'_>, info: &mut FunctionInfo) {
    let Some(source) = body_source(db, function) else {
        return;
    };
    let Some(base) = item_start(db, source.file, source.item) else {
        return;
    };
    let spans = item_span_map(db, source.file);
    info.itemize_parameters(&|span| segmented_to_item_relative(spans, base, &span));
}

/// Rewrite spans stored in item coordinates into the segmented file coordinates used by the
/// package scope.
pub(crate) fn project_body_spans<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
    file: usize,
    model: &mut SemanticModel,
) {
    #[cfg(feature = "assembly_probe")]
    crate::assembly_probe::record_project_body_spans();
    let Some(source) = body_source(db, function) else {
        return;
    };
    let Some(base) = item_start(db, source.file, source.item) else {
        return;
    };
    let spans = item_span_map(db, source.file);
    model.map_positions(file, &|owner, position| {
        debug_assert_eq!(owner, file);
        spans.relative(base + position)
    });
}

/// Map diagnostics and effects from item coordinates into segmented file coordinates.
pub(crate) fn project_body_diagnostic_spans<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
    slice: &mut crate::semantic::ProjectedBodyForDiagnostics,
) {
    #[cfg(feature = "assembly_probe")]
    crate::assembly_probe::record_project_body_diagnostic_spans();
    let Some(source) = body_source(db, function) else {
        return;
    };
    let Some(base) = item_start(db, source.file, source.item) else {
        return;
    };
    let spans = item_span_map(db, source.file);
    let map = |position: usize| spans.relative(base + position);
    let map_range = |span: &mut std::ops::Range<usize>| {
        span.start = map(span.start);
        span.end = map(span.end);
    };
    for diagnostic in &mut slice.diagnostics {
        map_range(&mut diagnostic.span);
    }
    for effect in &mut slice.effects {
        map_range(&mut effect.span);
    }
}

/// What resolving one body adds to its file's model: locals, references, calls, effects and
/// diagnostics, in coordinates relative to the owning item.
pub(crate) struct BodyInference(pub(crate) Option<crate::semantic::SemanticModel>);

#[salsa::tracked(returns(copy))]
pub(crate) fn body_owner<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<(usize, usize)> {
    let scope = &package_scope(db, function.package(db)).scope;
    let index = function.position(db)?;
    (index < scope.declaration_count()).then(|| (index, scope.declaration_file(index)))
}

#[salsa::tracked(returns(ref))]
fn body_locals<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Vec<Local> {
    let Some((key, file)) = body_identity(db, function) else {
        return Vec::new();
    };
    let scoped = package_scope(db, function.package(db));
    let Some(index) = scoped.scope.callable_position(key) else {
        return Vec::new();
    };
    let mut locals = scoped.scope.body_locals(index, &scoped.models[file]);
    let Some(source) = body_source(db, function) else {
        return locals;
    };
    let Some(base) = item_start(db, source.file, source.item) else {
        return locals;
    };
    let spans = item_span_map(db, source.file);
    for local in &mut locals {
        local.map_visible(&|span| segmented_to_item_relative(spans, base, &span));
    }
    locals
}

#[salsa::tracked(returns(copy))]
fn body_identity<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<(BodyKey, usize)> {
    let (index, file) = body_owner(db, function)?;
    Some((
        package_scope(db, function.package(db))
            .scope
            .body_key(index),
        file,
    ))
}

/// Resolve a body against its own declaration and the names it uses.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn infer_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> BodyInference {
    BodyInference(
        infer_callable_model(db, function).map(|(mut model, resolver)| {
            if body_callable(db, function)
                .as_ref()
                .is_some_and(|info| !info.contracts.is_empty())
            {
                model.extend_diagnostics(contract_proof(db, function).diagnostics.iter().cloned());
            }
            if resolver.template_file.is_some()
                && let Some(source) = body_source(db, function)
                && let Some(ast::Item::Impl(implementation)) = item_ast(db, source.item).as_deref()
            {
                model.anchor_derived_body(resolver.file, &implementation.target.span);
            }
            model
        }),
    )
}

pub(super) fn infer_callable_model<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<(SemanticModel, super::resolver::BodyResolver<'db>)> {
    let (key, file) = body_identity(db, function)?;
    let block = function_body(db, function).as_ref()?;
    let resolver = body_resolver(db, function, key, file);
    let model = infer_callable(
        super::core_types(db),
        body_locals(db, function),
        key,
        block,
        &resolver,
    );
    Some((model, resolver))
}

pub(super) fn body_resolver<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
    key: BodyKey,
    file: usize,
) -> super::resolver::BodyResolver<'db> {
    super::resolver::BodyResolver {
        db,
        package: function.package(db),
        file,
        function,
        owner: key,
        template_file: template_file(db, function),
        defer_compile_attributes: true,
        compiling_resources: matches!(
            function.key(db).kind,
            super::CallableKind::Loader | super::CallableKind::Searcher
        ),
        implementation: matches!(
            function.key(db).kind,
            super::CallableKind::OperationFunction
                | super::CallableKind::Method
                | super::CallableKind::AssociatedFunction
        )
        .then_some(key),
    }
}

/// Attribute uses in a compile-time body can themselves call literals. Validate them after
/// inferring the body so those calls can compile that same body without a Salsa query cycle.
#[salsa::tracked(returns(ref), no_eq)]
pub(super) fn deferred_body_attributes<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<SemanticModel> {
    let body = infer_body(db, function).0.as_ref()?;
    let (key, file) = body_identity(db, function)?;
    let resolver = super::resolver::BodyResolver {
        defer_compile_attributes: false,
        ..body_resolver(db, function, key, file)
    };
    Some(crate::semantic::resolve_deferred_attributes(
        body, file, &resolver, key,
    ))
}

#[salsa::tracked(returns(ref))]
pub(super) fn contract_proof<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> crate::semantic::contracts::proof::Proof {
    use crate::semantic::contracts::proof;
    let Some((key, file)) = body_identity(db, function) else {
        return proof::Proof::default();
    };
    let Some(info) = body_callable(db, function)
        .as_ref()
        .filter(|info| !info.contracts.is_empty())
    else {
        return proof::Proof::default();
    };
    let Some(source) = body_source(db, function) else {
        return proof::Proof::default();
    };
    let Some(ast) = item_ast(db, source.item)
        .as_deref()
        .and_then(|item| source.path.item_function(item))
    else {
        return proof::Proof::default();
    };
    proof::declaration(
        info,
        ast,
        &body_resolver(db, function, key, file),
        super::core_types(db),
    )
}

/// One callable body in segmented file coordinates, for appending into [`super::file_model`].
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn body_projected_model<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<Arc<SemanticModel>> {
    let BodyInference(Some(body)) = infer_body(db, function) else {
        return None;
    };
    let (_, file_index) = body_owner(db, function)?;
    #[cfg(feature = "assembly_probe")]
    crate::assembly_probe::record_body_model_clone();
    let mut projected = body.clone();
    if !body.deferred_attributes.is_empty()
        && let Some(attributes) = deferred_body_attributes(db, function)
    {
        projected.append_body(attributes);
    }
    project_body_spans(db, function, file_index, &mut projected);
    Some(Arc::new(projected))
}
