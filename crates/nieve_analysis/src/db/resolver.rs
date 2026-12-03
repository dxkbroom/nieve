//! Typed resolver lookups. The declaration pass still produces the package's scope, and these
//! projections let a body depend only on the parts that it uses.

use nieve_base::Name;

use crate::semantic::{
    Candidates, CollectionImpl, DefKey, Record, Resolver, Type, TypeScope, model::FunctionInfo,
};

use super::{Db, PackageData, package_scope};

pub(super) struct BodyResolver<'db> {
    pub(super) db: &'db dyn Db,
    pub(super) package: PackageData,
    pub(super) file: usize,
    pub(super) implementation: Option<usize>,
}

impl Resolver for BodyResolver<'_> {
    fn function(&self, index: usize) -> &FunctionInfo {
        callable(self.db, self.package, index)
            .as_ref()
            .expect("resolved callable index")
    }

    fn record(&self, index: usize) -> &Record {
        record(self.db, self.package, index)
            .as_ref()
            .expect("resolved record index")
    }

    fn types(&self) -> &TypeScope {
        body_types(self.db, self.package, self.file, self.implementation)
    }

    fn constant(&self, name: Name) -> Option<&(DefKey, Option<Type>)> {
        constant(self.db, self.package, self.file, name).as_ref()
    }

    fn collection(&self, index: usize, entries: bool) -> Option<&CollectionImpl> {
        collection(self.db, self.package, index, entries).as_ref()
    }

    fn family(&self, name: Name) -> Option<&[usize]> {
        family(self.db, self.package, self.file, name).as_deref()
    }

    fn name(&self, name: Name) -> Option<&[usize]> {
        value_family(self.db, self.package, self.file, name).as_deref()
    }

    fn qualified(&self, module: &str, member: &str) -> Option<Vec<usize>> {
        qualified_family(
            self.db,
            self.package,
            self.file,
            Name::new(module),
            Name::new(member),
        )
        .clone()
    }

    fn operation(&self, name: &str) -> Option<Candidates> {
        operation(self.db, self.package, self.file, Name::new(name)).clone()
    }
}

#[salsa::tracked(returns(ref))]
fn callable(db: &dyn Db, package: PackageData, index: usize) -> Option<FunctionInfo> {
    package_scope(db, package).scope.callable(index).cloned()
}

#[salsa::tracked(returns(ref))]
fn record(db: &dyn Db, package: PackageData, index: usize) -> Option<Record> {
    package_scope(db, package).scope.record_at(index).cloned()
}

#[salsa::tracked(returns(ref))]
fn body_types(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<usize>,
) -> TypeScope {
    let scoped = package_scope(db, package);
    if file < scoped.models.len() {
        scoped.scope.scope(file, implementation).types().clone()
    } else {
        TypeScope::default()
    }
}

#[salsa::tracked(returns(ref))]
fn constant(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    name: Name,
) -> Option<(DefKey, Option<Type>)> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped.scope.scope(file, None).constant(name).cloned()
}

#[salsa::tracked(returns(ref))]
fn collection(
    db: &dyn Db,
    package: PackageData,
    index: usize,
    entries: bool,
) -> Option<CollectionImpl> {
    package_scope(db, package)
        .scope
        .scope(0, None)
        .collection(index, entries)
        .cloned()
}

#[salsa::tracked(returns(ref))]
fn family(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Option<Vec<usize>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped
        .scope
        .scope(file, None)
        .family(name)
        .map(<[_]>::to_vec)
}

#[salsa::tracked(returns(ref))]
fn value_family(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Option<Vec<usize>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped.scope.scope(file, None).name(name).map(<[_]>::to_vec)
}

#[salsa::tracked(returns(ref))]
fn qualified_family(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    module: Name,
    member: Name,
) -> Option<Vec<usize>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped
        .scope
        .scope(file, None)
        .qualified(module.as_str(), member.as_str())
}

#[salsa::tracked(returns(ref))]
fn operation(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Option<Candidates> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped.scope.scope(file, None).operation(name.as_str())
}
