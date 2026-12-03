//! Visible overload sets keyed by the using module and the referenced name.

use nieve_base::Name;

use super::{CallableKey, Db, ModuleId, module_paths, module_scope, package_scope};

/// The ordinary callable family visible under an unqualified name, including constructors.
/// Dependents stay cached when a different name gains an overload.
#[salsa::tracked(returns(ref))]
pub fn items_named<'db>(db: &'db dyn Db, module: ModuleId<'db>, name: Name) -> Vec<CallableKey> {
    module_scope(db, module)
        .callables
        .get(name.as_str())
        .cloned()
        .unwrap_or_default()
}

/// Operation implementations visible from this module, before receiver-type filtering.
/// An empty family means the operation is visible without any available implementation.
#[salsa::tracked(returns(ref))]
pub fn operation_overloads<'db>(
    db: &'db dyn Db,
    module: ModuleId<'db>,
    name: Name,
) -> Option<Vec<CallableKey>> {
    let package = module.package(db);
    let index = module_paths(db, package)
        .iter()
        .position(|path| path == module.path(db))?;
    let scoped = package_scope(db, package);
    scoped.scope.operation_overloads(index, name, &scoped.keys)
}
