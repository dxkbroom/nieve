//! What each callable throws, as a query that iterates to a fixpoint over call cycles.

use crate::semantic::{BodyKey, CallTarget, EffectSet};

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
        if let Some(errors) = &target.value_errors {
            effects.merge(&target.apply_effects(errors));
            continue;
        }
        if let Some(callee) = function_for_body(db, function.package(db), target.id) {
            effects.merge(&target.apply_effects(function_effects(db, callee)));
        }
    }
    if let Some(declared) = declared_errors(db, function) {
        effects = effects.with_errors(declared.iter().cloned());
    }
    effects
}

/// A callback's effects are needed while checking the result of its caller. Keep that
/// dependency in an effect-valued fixpoint so it never recurses through a body model.
#[salsa::tracked(returns(ref), cycle_fn = recover, cycle_initial = initial)]
pub(super) fn callback_effects<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> EffectSet {
    if let Some(declared) = effect_ceiling(db, function) {
        return declared.clone();
    }
    let mut effects = EffectSet::default();
    let inferred = super::bodies::infer_callable_model(db, function);
    let targets = declaration_effect_targets(db, function).iter().chain(
        inferred
            .as_ref()
            .into_iter()
            .flat_map(|(body, resolver)| body.effect_targets(resolver.owner)),
    );
    for target in targets {
        if let Some(errors) = &target.value_errors {
            effects.merge(&target.apply_effects(errors));
        } else if let Some(callee) = function_for_body(db, function.package(db), target.id) {
            effects.merge(&target.apply_effects(callback_effects(db, callee)));
        }
    }
    if let Some(declared) = declared_errors(db, function) {
        effects = effects.with_errors(declared.iter().cloned());
    }
    effects
}

#[salsa::tracked(returns(ref))]
fn declared_errors<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<EffectSet> {
    let index = function.position(db)?;
    package_scope(db, function.package(db))
        .scope
        .throws_ceiling(index)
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
    scoped.models[file]
        .effect_targets(scoped.scope.body_key(index))
        .cloned()
        .collect()
}

/// Effect inference is independent of the rest of a body model, such as locals and references.
#[salsa::tracked(returns(ref))]
fn effect_callees<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Vec<CallTarget> {
    let Some(owner) = callable_body_key(db, function) else {
        return Vec::new();
    };
    let body = infer_body(db, function).0.as_ref().into_iter();
    declaration_effect_targets(db, function)
        .iter()
        .chain(body.flat_map(|body| body.effect_targets(owner)))
        .cloned()
        .collect()
}

#[salsa::tracked(returns(copy))]
pub(super) fn function_for_body(
    db: &dyn Db,
    package: super::PackageData,
    owner: BodyKey,
) -> Option<FunctionId<'_>> {
    let scoped = package_scope(db, package);
    let index = scoped.scope.callable_position(owner)?;
    let key = scoped.keys.callables.get(index)?;
    Some(FunctionId::new(db, package, key.clone()))
}

#[salsa::tracked(returns(copy))]
pub(super) fn callable_body_key<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<BodyKey> {
    let index = function.position(db)?;
    Some(
        package_scope(db, function.package(db))
            .scope
            .body_key(index),
    )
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
    cycle: &salsa::Cycle,
    _last: &EffectSet,
    value: EffectSet,
    _function: FunctionId<'db>,
) -> EffectSet {
    const MAX_EFFECT_ITERATIONS: u32 = 64;
    if cycle.iteration() < MAX_EFFECT_ITERATIONS {
        value
    } else {
        let mut conservative: EffectSet = [crate::semantic::Type::Builtin(
            crate::semantic::Primitive::Any,
        )]
        .into_iter()
        .collect();
        conservative.suspends = true;
        conservative
    }
}
