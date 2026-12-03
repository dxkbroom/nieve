//! What each callable throws, as a query that iterates to a fixpoint over call cycles.

use crate::semantic::EffectSet;

use super::{Db, FunctionId, bodies::infer_body, package_scope};

/// What a callable throws: its declared `throws` type, or else the union of what its calls
/// throw. Mutually recursive callables form a query cycle; salsa iterates it from empty sets
/// until the sets stop growing, which gives the least fixpoint.
#[salsa::tracked(
    returns(ref),
    cycle_fn = recover,
    cycle_initial = initial
)]
pub(crate) fn function_effects<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> EffectSet {
    let package = function.package(db);
    let scoped = package_scope(db, package);
    let Some(index) = function.position(db) else {
        return EffectSet::default();
    };
    let scope = &scoped.scope;
    let mut models = Vec::new();
    if let Some(file) = scope.callable_file(index) {
        models.push(&scoped.models[file]);
        if let Some(body) = &infer_body(db, function).0 {
            models.push(body);
        }
    }
    scope.callable_effects(index, &models, |callee| {
        function_effects(db, FunctionId::at(db, package, callee)).clone()
    })
}

fn initial<'db>(
    _db: &'db dyn Db,
    _id: salsa::Id,
    _last: Option<&EffectSet>,
    _function: FunctionId<'db>,
) -> EffectSet {
    EffectSet::default()
}

fn recover<'db>(
    _db: &'db dyn Db,
    _cycle: &salsa::Cycle,
    _last: &EffectSet,
    value: EffectSet,
    _function: FunctionId<'db>,
) -> EffectSet {
    value
}
