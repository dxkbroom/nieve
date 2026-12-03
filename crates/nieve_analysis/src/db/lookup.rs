//! Visible overload sets keyed by the using module and the referenced name.

use nieve_base::Name;

use super::{
    CallableKey, Db, ModuleId, StructId, module_paths, module_scope, package_scope, struct_data,
};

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

/// Inherent methods and associated functions of `id` named `name`. Dependents stay cached when
/// another type, or another name on this type, gains a member.
#[salsa::tracked(returns(ref))]
pub fn methods_named<'db>(db: &'db dyn Db, id: StructId<'db>, name: Name) -> Vec<CallableKey> {
    let Some(data) = struct_data(db, id) else {
        return Vec::new();
    };
    data.methods
        .iter()
        .chain(&data.associated_functions)
        .filter(|key| key.name == name.as_str())
        .cloned()
        .collect()
}
