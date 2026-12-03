//! Per-callable signatures and per-struct shapes, projected from the package scope.
//!
//! Each query compares its result, so a change to the package scope re-runs only the queries
//! that read a changed signature.

pub use crate::semantic::{
    CallableKey, CallableKind, EnumData, EnumKey, FieldData, FunctionSignature, ModuleScope,
    ParameterSignature, StructData, StructKey, VariantData, VariantPayload,
};

use std::collections::HashMap;

use super::{Db, PackageData, module_paths, package_scope};

/// A callable seen by a package's analysis: a function, initializer, collection constructor,
/// operation function or struct builder, by its [`CallableKey`] (module, name, kind and
/// overload). It does not change when other callables are added or removed.
#[salsa::interned(debug)]
pub struct FunctionId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(ref)]
    pub key: crate::semantic::CallableKey,
}

/// A struct seen by a package's analysis, by its [`StructKey`].
#[salsa::interned(debug)]
pub struct StructId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(ref)]
    pub key: crate::semantic::StructKey,
}

impl<'db> FunctionId<'db> {
    /// The callable's position in the current package scope, or `None` if it no longer exists.
    pub(crate) fn position(self, db: &'db dyn Db) -> Option<usize> {
        package_scope(db, self.package(db))
            .keys
            .callable_index
            .get(self.key(db))
            .copied()
    }
}

/// Every declared callable of `package` and of the packages it sees, in declaration order.
/// Struct builders have ids too but are not listed.
#[salsa::tracked(returns(ref))]
pub fn package_functions(db: &dyn Db, package: PackageData) -> Vec<FunctionId<'_>> {
    let scoped = package_scope(db, package);
    scoped.keys.callables[..scoped.scope.declaration_count()]
        .iter()
        .map(|key| FunctionId::new(db, package, key.clone()))
        .collect()
}

/// An enum seen by a package's analysis, by its [`EnumKey`].
#[salsa::interned(debug)]
pub struct EnumId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(ref)]
    pub key: crate::semantic::EnumKey,
}

/// Every struct of `package` and of the packages it sees, in declaration order.
#[salsa::tracked(returns(ref))]
pub fn package_structs(db: &dyn Db, package: PackageData) -> Vec<StructId<'_>> {
    package_scope(db, package)
        .keys
        .structs
        .iter()
        .map(|key| StructId::new(db, package, key.clone()))
        .collect()
}

/// Every enum of `package` and of the packages it sees, in declaration order.
#[salsa::tracked(returns(ref))]
pub fn package_enums(db: &dyn Db, package: PackageData) -> Vec<EnumId<'_>> {
    package_scope(db, package)
        .keys
        .enums
        .iter()
        .map(|key| EnumId::new(db, package, key.clone()))
        .collect()
}

/// The package scope still resolves signature types. Publish each result in its own tracked
/// field so callers observe the changed signature rather than the enclosing scope.
#[salsa::tracked]
struct ResolvedSignature<'db> {
    id: FunctionId<'db>,
    #[tracked]
    #[returns(ref)]
    value: FunctionSignature,
}

#[salsa::tracked(returns(ref))]
fn resolved_signatures<'db>(
    db: &'db dyn Db,
    package: PackageData,
) -> HashMap<FunctionId<'db>, ResolvedSignature<'db>> {
    let scoped = package_scope(db, package);
    package_functions(db, package)
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(index, id)| {
            let value = scoped.scope.function_signature(index, &scoped.keys)?;
            Some((id, ResolvedSignature::new(db, id, value)))
        })
        .collect()
}

/// The signature of a callable. Its value is derived from body-free items.
#[salsa::tracked(returns(ref))]
pub fn function_signature<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<FunctionSignature> {
    let signature = resolved_signatures(db, function.package(db)).get(&function)?;
    Some(signature.value(db).clone())
}

#[salsa::tracked]
struct ResolvedStruct<'db> {
    id: StructId<'db>,
    #[tracked]
    #[returns(ref)]
    value: StructData,
}

#[salsa::tracked(returns(ref))]
fn resolved_structs<'db>(
    db: &'db dyn Db,
    package: PackageData,
) -> HashMap<StructId<'db>, ResolvedStruct<'db>> {
    let scoped = package_scope(db, package);
    package_structs(db, package)
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(index, id)| {
            let value = scoped.scope.struct_data(index, &scoped.keys)?;
            Some((id, ResolvedStruct::new(db, id, value)))
        })
        .collect()
}

/// The name and fields of a struct. Its value is derived from body-free items.
#[salsa::tracked(returns(ref))]
pub fn struct_data<'db>(db: &'db dyn Db, id: StructId<'db>) -> Option<StructData> {
    let record = resolved_structs(db, id.package(db)).get(&id)?;
    Some(record.value(db).clone())
}

#[salsa::tracked]
struct ResolvedEnum<'db> {
    id: EnumId<'db>,
    #[tracked]
    #[returns(ref)]
    value: EnumData,
}

#[salsa::tracked(returns(ref))]
fn resolved_enums<'db>(
    db: &'db dyn Db,
    package: PackageData,
) -> HashMap<EnumId<'db>, ResolvedEnum<'db>> {
    let scoped = package_scope(db, package);
    package_enums(db, package)
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(index, id)| {
            let value = scoped.scope.enum_data(index, &scoped.keys)?;
            Some((id, ResolvedEnum::new(db, id, value)))
        })
        .collect()
}

/// The name and variants of an enum. Its value is derived from body-free items.
#[salsa::tracked(returns(ref))]
pub fn enum_data<'db>(db: &'db dyn Db, id: EnumId<'db>) -> Option<EnumData> {
    let enumeration = resolved_enums(db, id.package(db)).get(&id)?;
    Some(enumeration.value(db).clone())
}

/// A module of a package's analysis, by its path (such as `app::main` or `nv::num`; a
/// detached file uses its path).
#[salsa::interned(debug)]
pub struct ModuleId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(ref)]
    pub path: String,
}

/// Every module of `package`'s analysis, in input order.
#[salsa::tracked(returns(ref))]
pub fn package_modules(db: &dyn Db, package: PackageData) -> Vec<ModuleId<'_>> {
    module_paths(db, package)
        .iter()
        .map(|module| ModuleId::new(db, package, module.clone()))
        .collect()
}

#[salsa::tracked]
struct ModuleNames<'db> {
    module: ModuleId<'db>,
    #[tracked]
    #[returns(ref)]
    value: ModuleScope,
}

/// Publish visible names separately for each module. While the scope builder still resolves
/// imports and types in aggregate, the handles remain valid until the module set changes.
#[salsa::tracked(returns(ref))]
fn module_names<'db>(
    db: &'db dyn Db,
    package: PackageData,
) -> HashMap<ModuleId<'db>, ModuleNames<'db>> {
    let scoped = package_scope(db, package);
    let mut modules = HashMap::new();
    for (index, &id) in package_modules(db, package).iter().enumerate() {
        modules.entry(id).or_insert_with(|| {
            let value = scoped.scope.module_scope(index, &scoped.keys);
            ModuleNames::new(db, id, value)
        });
    }
    modules
}

/// What names mean inside one module. The query executes only when that module's visible names
/// change, for example when a selective import gains an overload.
#[salsa::tracked(returns(ref))]
pub fn module_scope<'db>(db: &'db dyn Db, module: ModuleId<'db>) -> ModuleScope {
    module_names(db, module.package(db))
        .get(&module)
        .map(|names| names.value(db).clone())
        .unwrap_or_default()
}

/// The rendered type of a constant visible to `module`, when analysis knows its type.
#[salsa::tracked(returns(ref))]
pub fn constant_type<'db>(
    db: &'db dyn Db,
    module: ModuleId<'db>,
    constant: nieve_base::Name,
) -> Option<String> {
    module_scope(db, module)
        .constants
        .get(constant.as_str())
        .cloned()
        .flatten()
}
