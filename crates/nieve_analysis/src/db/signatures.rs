//! Per-callable signatures and per-struct shapes, projected from the package scope.
//!
//! Each query compares its result, so a change to the package scope re-runs only the queries
//! that read a changed signature.

pub use crate::semantic::{
    CallableKey, CallableKind, FieldData, FunctionSignature, ParameterSignature, StructData,
    StructKey,
};

use super::{Db, PackageData, package_scope};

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
    /// The callable at `position` in the current package scope.
    pub(crate) fn at(db: &'db dyn Db, package: PackageData, position: usize) -> Self {
        let key = package_scope(db, package).keys.callables[position].clone();
        Self::new(db, package, key)
    }

    /// The callable's position in the current package scope, or `None` if it no longer exists.
    pub(crate) fn position(self, db: &'db dyn Db) -> Option<usize> {
        package_scope(db, self.package(db))
            .keys
            .callable_index
            .get(self.key(db))
            .copied()
    }
}

impl<'db> StructId<'db> {
    /// The struct's position in the current package scope, or `None` if it no longer exists.
    pub(crate) fn position(self, db: &'db dyn Db) -> Option<usize> {
        package_scope(db, self.package(db))
            .keys
            .struct_index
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

/// The signature of a callable. It does not depend on any body.
#[salsa::tracked(returns(ref))]
pub fn function_signature<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<FunctionSignature> {
    let scoped = package_scope(db, function.package(db));
    scoped
        .scope
        .function_signature(function.position(db)?, &scoped.keys)
}

/// The name and fields of a struct. It does not depend on any body.
#[salsa::tracked(returns(ref))]
pub fn struct_data<'db>(db: &'db dyn Db, id: StructId<'db>) -> Option<StructData> {
    let scoped = package_scope(db, id.package(db));
    scoped.scope.struct_data(id.position(db)?, &scoped.keys)
}
