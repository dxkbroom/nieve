//! Per-callable bodies and their resolution.

use crate::ast;

use super::{Db, FunctionId, package_inputs, package_scope, virtual_file};

/// The body of a callable in body-independent coordinates, or `None` for a declaration without
/// one. It stays equal while other bodies change.
#[salsa::tracked(returns(ref))]
pub fn function_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<ast::Block> {
    let package = function.package(db);
    let scope = &package_scope(db, package).scope;
    let index = function.position(db)?;
    if index >= scope.declaration_count() {
        return None;
    }
    let file = package_inputs(db, package).files[scope.declaration_file(index)];
    scope.paths[index]
        .get(&virtual_file(db, file).ast)?
        .body
        .clone()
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
