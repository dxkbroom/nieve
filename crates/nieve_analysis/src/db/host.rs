//! The host functions a callable or module can reach, as queries that iterate to a fixpoint over
//! cycles.
//!
//! Reaching means naming, not only calling: a function bound to a local, passed as an argument,
//! returned or stored can be called later, so a capability check that only followed direct
//! calls would under-report.

use std::collections::BTreeSet;

use super::{CallableKey, Db, FunctionId, ModuleId, bodies::infer_body, package_scope};

/// The host functions that calling `function` can reach: `function` itself if the host
/// implements it, otherwise every host function its body or parameter defaults name (called or
/// used as a value, reachable or not), directly or through other callables they name. An
/// overloaded name used as a value counts every overload. Mutually recursive callables form a
/// query cycle that salsa iterates from empty sets until they stop growing.
#[salsa::tracked(
    returns(ref),
    cycle_fn = recover,
    cycle_initial = initial
)]
pub fn function_host_calls<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    let package = function.package(db);
    let scoped = package_scope(db, package);
    let Some(index) = function.position(db) else {
        return BTreeSet::new();
    };
    let scope = &scoped.scope;
    if scope.is_host_callable(index) {
        return BTreeSet::from([function.key(db).clone()]);
    }
    let Some(file) = scope.callable_file(index) else {
        return BTreeSet::new();
    };
    let mut models = vec![&scoped.models[file]];
    if let Some(body) = &infer_body(db, function).0 {
        models.push(body);
    }
    let mut calls = BTreeSet::new();
    for used in scope.uses(scope.body_key(index), &models) {
        let Some(callee) = super::effects::function_for_body(db, package, used) else {
            continue;
        };
        calls.extend(function_host_calls(db, callee).iter().cloned());
    }
    calls
}

fn initial<'db>(
    _db: &'db dyn Db,
    _id: salsa::Id,
    _last: Option<&BTreeSet<CallableKey>>,
    _function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    BTreeSet::new()
}

fn recover<'db>(
    _db: &'db dyn Db,
    _cycle: &salsa::Cycle,
    _last: &BTreeSet<CallableKey>,
    value: BTreeSet<CallableKey>,
    _function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    value
}

/// The host functions that the callables declared in `module` can reach, sorted by key. A
/// host can check this list before it runs a script, for example to refuse one that reaches
/// a function it does not grant. Constants cannot name functions, so file-level code reaches
/// nothing of its own.
#[salsa::tracked(returns(ref))]
pub fn module_host_calls<'db>(db: &'db dyn Db, module: ModuleId<'db>) -> Vec<CallableKey> {
    let package = module.package(db);
    let mut calls = BTreeSet::new();

    for &function in super::package_functions(db, package) {
        if function.key(db).module == *module.path(db) {
            calls.extend(function_host_calls(db, function).iter().cloned());
        }
    }
    calls.into_iter().collect()
}
