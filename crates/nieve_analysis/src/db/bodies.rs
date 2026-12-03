//! Per-callable bodies and their resolution.

use crate::{
    ast::{self, MapPositions as _},
    semantic::NodePath,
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

/// Resolve one callable's body against the package scope. It depends on the scope and on this
/// body only, so editing another body does not re-run it.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn infer_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> BodyInference {
    let package = function.package(db);
    let scoped = package_scope(db, package);
    let Some(index) = function.position(db) else {
        return BodyInference(None);
    };
    BodyInference(function_body(db, function).as_ref().map(|block| {
        let file = scoped.scope.declaration_file(index);
        scoped.scope.infer_body(index, block, &scoped.models[file])
    }))
}
