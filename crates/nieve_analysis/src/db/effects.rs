//! What each callable throws, as a query that iterates to a fixpoint over call cycles.

use crate::semantic::EffectSet;

use super::{Db, FunctionId, bodies::infer_body, package_scope};

/// What a callable throws: its declared `throws` type, or else the union of what its calls
/// throw. Mutually recursive callables form a query cycle; salsa iterates it from empty sets
/// until the sets stop growing, which gives the same least fixpoint as the whole-package loop.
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

/// Check [`function_effects`] against the whole-package fixpoint for every callable of
/// `package`. Returns the number of callables compared, or the first that differs.
#[doc(hidden)]
pub fn check_function_effects(db: &dyn Db, package: super::PackageData) -> Result<usize, String> {
    let scoped = package_scope(db, package);
    let scope = &scoped.scope;
    let mut models = scoped.models.clone();
    for &function in super::package_functions(db, package) {
        if let Some(body) = &infer_body(db, function).0 {
            let Some(index) = function.position(db) else {
                continue;
            };
            let file = scope.declaration_file(index);
            models[file].append_body(body);
        }
    }
    let expected = scope.infer_effects(&models);
    for (index, expected) in expected.iter().enumerate() {
        let actual = function_effects(db, FunctionId::at(db, package, index));
        if actual != expected {
            return Err(format!(
                "callable {index}: query {:?}, fixpoint {:?}",
                actual.label(),
                expected.label()
            ));
        }
    }
    Ok(expected.len())
}
