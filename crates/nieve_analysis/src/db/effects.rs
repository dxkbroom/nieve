//! What each callable throws, as a query that iterates to a fixpoint over call cycles.

use crate::semantic::{CallTarget, EffectSet};

use super::{
    Db, FunctionId,
    bodies::{body_owner, infer_body},
    package_scope,
};

/// What a callable throws: its declared `throws` type, or else the union of what its calls
/// throw. Mutually recursive callables form a query cycle; salsa iterates it from empty sets
/// until the sets stop growing, which gives the least fixpoint.
#[salsa::tracked(
    returns(ref),
    cycle_fn = recover,
    cycle_initial = initial
)]
pub(crate) fn function_effects<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> EffectSet {
    if let Some(declared) = effect_ceiling(db, function) {
        return declared.clone();
    }
    let mut effects = EffectSet::default();
    for target in effect_callees(db, function) {
        if let Some(callee) = effect_callee(db, function.package(db), target.id) {
            effects.extend(target.each_error(function_effects(db, callee)));
        }
    }
    effects
}

/// An explicit clause fixes the exported effects, including a clause that names `Never`.
#[salsa::tracked(returns(ref))]
fn effect_ceiling<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<EffectSet> {
    let index = function.position(db)?;
    package_scope(db, function.package(db))
        .scope
        .effect_ceiling(index)
}

#[salsa::tracked(returns(ref))]
fn declaration_effect_targets<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Vec<CallTarget> {
    let Some((index, file)) = body_owner(db, function) else {
        return Vec::new();
    };
    let scoped = package_scope(db, function.package(db));
    scoped.models[file].effect_targets(index).cloned().collect()
}

/// Effect inference is independent of the rest of a body model, such as locals and references.
#[salsa::tracked(returns(ref))]
fn effect_callees<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Vec<CallTarget> {
    let Some((index, _)) = body_owner(db, function) else {
        return Vec::new();
    };
    let body = infer_body(db, function).0.as_ref().into_iter();
    declaration_effect_targets(db, function)
        .iter()
        .chain(body.flat_map(|body| body.effect_targets(index)))
        .cloned()
        .collect()
}

#[salsa::tracked(returns(copy))]
fn effect_callee(db: &dyn Db, package: super::PackageData, index: usize) -> Option<FunctionId<'_>> {
    let key = package_scope(db, package).keys.callables.get(index)?;
    Some(FunctionId::new(db, package, key.clone()))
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
