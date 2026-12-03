//! Per-callable signatures and per-struct shapes, projected from the package scope.
//!
//! Each query compares its result, so a change to the package scope re-runs only the queries
//! that read a changed signature.

pub use crate::semantic::{FieldData, FunctionSignature, ParameterSignature, StructData};

use super::{Db, PackageData, package_scope};

/// A declared callable of a package: a function, initializer, collection constructor or
/// operation function, by its position among the package's callables.
#[salsa::interned(debug)]
pub struct FunctionId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(copy)]
    pub index: usize,
}

/// A struct of a package, by its position among the package's structs.
#[salsa::interned(debug)]
pub struct StructId<'db> {
    #[returns(copy)]
    pub package: PackageData,
    #[returns(copy)]
    pub index: usize,
}

/// Every declared callable of `package` and of the packages it sees, in declaration order.
#[salsa::tracked(returns(ref))]
pub fn package_functions(db: &dyn Db, package: PackageData) -> Vec<FunctionId<'_>> {
    let count = package_scope(db, package).scope.declaration_count();
    (0..count)
        .map(|index| FunctionId::new(db, package, index))
        .collect()
}

/// Every struct of `package` and of the packages it sees, in declaration order.
#[salsa::tracked(returns(ref))]
pub fn package_structs(db: &dyn Db, package: PackageData) -> Vec<StructId<'_>> {
    let count = package_scope(db, package).scope.struct_count();
    (0..count)
        .map(|index| StructId::new(db, package, index))
        .collect()
}

/// The signature of a callable. It does not depend on any body.
#[salsa::tracked(returns(ref))]
pub fn function_signature<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<FunctionSignature> {
    package_scope(db, function.package(db))
        .scope
        .function_signature(function.index(db))
}

/// The name and fields of a struct. It does not depend on any body.
#[salsa::tracked(returns(ref))]
pub fn struct_data<'db>(db: &'db dyn Db, id: StructId<'db>) -> Option<StructData> {
    package_scope(db, id.package(db))
        .scope
        .struct_data(id.index(db))
}
