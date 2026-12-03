//! Per-callable bodies and their resolution.

use crate::{
    ast::{self, MapPositions as _},
    semantic::{BodyKey, NodePath, infer_callable, model::Local},
};

use super::{
    Db, FunctionId, ItemId, SourceFile, item_ast, item_tree, items::item_span_map, package_inputs,
    package_scope,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BodySource {
    file: SourceFile,
    item: ItemId,
    ordinal: usize,
    path: NodePath,
}

#[salsa::tracked(returns(copy))]
fn body_source<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<BodySource> {
    let package = function.package(db);
    let scope = &package_scope(db, package).scope;
    let index = function.position(db)?;
    let &path = scope.paths.get(index)?;
    let file = package_inputs(db, package).files[scope.declaration_file(index)];
    let (ordinal, item) = item_tree(db, file).callable_item(path)?;
    Some(BodySource {
        file,
        item,
        ordinal,
        path,
    })
}

/// Bridge the item-relative body into the scope's segmented coordinates. The encoded offset
/// stays equal even when intervening bytes move following items.
#[salsa::tracked(returns(copy))]
fn body_coordinates<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<(usize, usize)> {
    let source = body_source(db, function)?;
    let item = item_ast(db, source.item).as_deref()?;
    let body = source.path.item_function(item)?.body.as_ref()?;
    let location = source.file.items(db).get(source.ordinal)?;
    let spans = item_span_map(db, source.file);
    Some((
        spans.relative(location.start + body.span.start),
        spans.relative(location.start + body.span.end),
    ))
}

/// The body of a callable in body-independent coordinates, or `None` for a declaration without
/// one. Its syntax comes from the callable's item.
#[salsa::tracked(returns(ref))]
pub fn function_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<ast::Block> {
    let source = body_source(db, function)?;
    let item = item_ast(db, source.item).as_deref()?;
    let mut body = source.path.item_function(item)?.body.clone()?;
    let (start, end) = body_coordinates(db, function)?;
    let local = body.span.clone();
    body.map_positions(&mut |position| {
        if position == local.end {
            end
        } else {
            start + (position - local.start)
        }
    });
    Some(body)
}

/// What resolving one body adds to its file's model: locals, references, calls, effects and
/// diagnostics, in body-independent coordinates.
pub(crate) struct BodyInference(pub(crate) Option<crate::semantic::SemanticModel>);

#[salsa::tracked(returns(copy))]
pub(super) fn body_owner<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<(usize, usize)> {
    let scope = &package_scope(db, function.package(db)).scope;
    let index = function.position(db)?;
    (index < scope.declaration_count()).then(|| (index, scope.declaration_file(index)))
}

#[salsa::tracked(returns(ref))]
fn body_locals<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Vec<Local> {
    let Some((index, file)) = body_owner(db, function) else {
        return Vec::new();
    };
    let scoped = package_scope(db, function.package(db));
    scoped.scope.body_locals(index, &scoped.models[file])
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
    let Some((key, file)) = body_identity(db, function) else {
        return BodyInference(None);
    };
    BodyInference(function_body(db, function).as_ref().map(|block| {
        let resolver = super::resolver::BodyResolver {
            db,
            package: function.package(db),
            file,
            implementation: matches!(
                function.key(db).kind,
                super::CallableKind::CollectionConstructor | super::CallableKind::OperationFunction
            )
            .then_some(key),
        };
        infer_callable(
            super::core_types(db),
            body_locals(db, function),
            key,
            block,
            &resolver,
        )
    }))
}
