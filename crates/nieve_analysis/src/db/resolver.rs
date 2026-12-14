//! Typed resolver lookups. The declaration pass still produces the package's scope, and these
//! projections let a body depend only on the parts that it uses.

use std::{borrow::Cow, sync::Arc};

use nieve_base::Name;
use nieve_syntax::ProjectPermission;

use crate::semantic::{
    AttributeDeclarationInfo, BodyKey, BuiltinTypeInfo, Candidates, Conformance, DefKey, EffectSet,
    EnumShape, ItemKey, LangItem, MethodOwner, OperationRole, Resolver, Type, TypeLookup,
    contracts::Contracts, model::FunctionInfo,
};

use super::{Db, FunctionId, PackageData, bodies::body_callable, package_scope};

pub(super) struct BodyResolver<'db> {
    pub(super) db: &'db dyn Db,
    pub(super) package: PackageData,
    pub(super) file: usize,
    pub(super) function: FunctionId<'db>,
    pub(super) owner: BodyKey,
    pub(super) template_file: Option<usize>,
    pub(super) implementation: Option<BodyKey>,
    pub(super) defer_compile_attributes: bool,
    pub(super) compiling_resources: bool,
}

impl BodyResolver<'_> {
    fn lexical_file(&self) -> usize {
        self.template_file.unwrap_or(self.file)
    }
}

impl TypeLookup for BodyResolver<'_> {
    fn contract_schema(&self) -> &crate::semantic::contracts::Schema {
        package_scope(self.db, self.package)
            .scope
            .contract_schema(self.file)
    }

    fn effect_owner(&self, name: Name) -> Option<ItemKey> {
        *effect_owner(self.db, self.package, self.file, self.implementation, name)
    }

    fn effect_named(&self, name: Name) -> Option<&EffectSet> {
        body_callable(self.db, self.function)
            .as_ref()
            .and_then(|callable| callable.generic_effect(name))
            .or_else(|| {
                named_effect(self.db, self.package, self.file, self.implementation, name).as_ref()
            })
    }

    fn type_named(&self, name: &str) -> Option<&Type> {
        named_type(
            self.db,
            self.package,
            self.file,
            self.implementation,
            Name::new(name),
        )
        .as_ref()
    }

    fn type_alias(&self, name: &str) -> Option<ItemKey> {
        *type_alias_key(
            self.db,
            self.package,
            self.file,
            self.implementation,
            Name::new(name),
        )
    }

    fn builtin_alias(&self, name: &str) -> Option<&BuiltinTypeInfo> {
        builtin_alias(
            self.db,
            self.package,
            self.file,
            self.implementation,
            Name::new(name),
        )
        .as_ref()
    }

    fn requirement_key(&self, name: Name) -> Option<ItemKey> {
        match self.requirement_reference(name)? {
            DefKey::Item(key) => Some(key),
            _ => None,
        }
    }
}

impl Resolver for BodyResolver<'_> {
    fn in_derive(&self) -> bool {
        self.template_file.is_some()
    }

    fn callback_effects(&self, key: BodyKey) -> Option<EffectSet> {
        let function = super::effects::function_for_body(self.db, self.package, key)?;
        Some(super::effects::callback_effects(self.db, function).clone())
    }

    fn source_file(&self) -> usize {
        self.file
    }

    fn compile_time_callable(&self, function: &FunctionInfo) -> bool {
        super::package_scope(self.db, self.package)
            .scope
            .compile_time_callable(self.file, function)
    }

    fn evaluate_literal(
        &self,
        expression: crate::eval::Expression,
    ) -> Option<Result<crate::eval::Value, crate::eval::Error>> {
        Some(self.evaluate_const(expression))
    }

    fn evaluate_const(
        &self,
        expression: crate::eval::Expression,
    ) -> Result<crate::eval::Value, crate::eval::Error> {
        super::evaluation::evaluate_in_package(self.db, self.package, expression)
    }

    fn literal_targets(&self, name: Name) -> Vec<BodyKey> {
        literal_targets(self.db, self.package, self.file, name).clone()
    }

    fn numeric_literal(&self, primitive: crate::semantic::Primitive) -> Option<BodyKey> {
        numeric_literal(self.db, self.package, primitive)
    }

    fn default_text_literal(&self) -> Option<BodyKey> {
        default_text_literal(self.db, self.package)
    }

    fn default_char_literal(&self) -> Option<BodyKey> {
        default_char_literal(self.db, self.package)
    }

    fn default_bytes_literal(&self) -> Option<BodyKey> {
        default_bytes_literal(self.db, self.package)
    }

    fn prefixed_text_literals(&self, owner: MethodOwner) -> Vec<BodyKey> {
        prefixed_text_literals(self.db, self.package, self.file, owner).clone()
    }

    fn check_attributes(
        &self,
        model: &mut crate::semantic::SemanticModel,
        annotations: &[crate::ast::Annotation],
        target: crate::semantic::AttributeTarget,
    ) {
        if annotations.is_empty() {
            return;
        }
        if self.defer_compile_attributes
            && self.function(self.owner).phase != crate::ast::CallablePhase::Runtime
        {
            model
                .deferred_attributes
                .push((target, annotations.to_vec()));
            return;
        }
        crate::semantic::check_attribute_uses(
            model,
            self,
            self.file,
            annotations,
            target,
            self.owner,
        );
    }

    fn attribute_family(&self, name: Name) -> &[Arc<AttributeDeclarationInfo>] {
        attribute_family(self.db, self.package, self.file, name)
    }

    fn attribute_names(&self) -> Vec<Name> {
        attribute_names(self.db, self.package, self.file).clone()
    }

    fn allows_compiler_attributes(&self, permission: ProjectPermission) -> bool {
        allows_compiler_attributes(self.db, self.package, self.file, permission)
    }

    fn public_constant_reference(&self, name: Name) -> Option<DefKey> {
        public_constant_reference(self.db, self.package, self.file, name)
    }

    fn module_reference(&self, path: Name) -> Option<crate::FileId> {
        module_reference(self.db, self.package, self.file, path)
    }

    fn reference_module_name(&self, module: crate::FileId) -> Option<Name> {
        reference_module_name(self.db, self.package, self.file, module)
    }

    fn parameter_reference(&self, name: Name) -> Option<DefKey> {
        body_callable(self.db, self.function)
            .as_ref()?
            .parameter_reference(name)
    }

    fn requirement_reference(&self, name: Name) -> Option<DefKey> {
        *requirement_reference(self.db, self.package, self.file, name)
    }

    fn requirement_type(&self, key: ItemKey) -> Option<&Type> {
        requirement_type(self.db, self.package, key).as_ref()
    }

    fn lang_type(&self, role: LangItem) -> Option<&Type> {
        lang_type(self.db, self.package, role).as_ref()
    }

    fn function(&self, key: BodyKey) -> &FunctionInfo {
        if key == self.owner {
            body_callable(self.db, self.function)
                .as_ref()
                .expect("resolved callable index")
        } else {
            callable(self.db, self.package, key)
                .as_ref()
                .expect("resolved callable index")
        }
    }

    fn contracts(&self, key: BodyKey) -> Contracts {
        if self.function(key).contracts.is_empty() {
            return Contracts::default();
        }
        let function = if key == self.owner {
            Some(self.function)
        } else {
            super::effects::function_for_body(self.db, self.package, key)
        };
        function.map_or_else(Contracts::default, |function| {
            verified_contracts(self.db, function).clone()
        })
    }

    fn mutable_fields(&self, key: ItemKey) -> Option<&[bool]> {
        mutable_fields(self.db, self.package, key).as_deref()
    }

    fn field_visible(&self, key: ItemKey, index: usize) -> bool {
        // Keyed like `mutable_fields` so inserting an unrelated record does not re-run bodies
        // that only checked visibility of an unchanged type.
        public_fields(self.db, self.package, key)
            .as_ref()
            .is_some_and(|(file, fields)| {
                *file == self.lexical_file() || fields.get(index).copied().unwrap_or(false)
            })
    }

    fn constant(&self, name: Name) -> Option<&(DefKey, Option<Type>)> {
        constant(self.db, self.package, self.lexical_file(), name).as_ref()
    }

    fn pattern_constant(&self, path: Name) -> Option<&(DefKey, Option<Type>)> {
        pattern_constant(self.db, self.package, self.lexical_file(), path).as_ref()
    }

    fn family(&self, name: Name) -> Option<Cow<'_, [BodyKey]>> {
        if self.compiling_resources
            && let Some(keys) =
                resource_family(self.db, self.package, self.lexical_file(), None, name)
        {
            return Some(Cow::Borrowed(keys));
        }
        family(self.db, self.package, self.lexical_file(), name)
            .as_deref()
            .map(Cow::Borrowed)
    }

    fn name(&self, name: Name) -> Option<Cow<'_, [BodyKey]>> {
        if self.compiling_resources
            && let Some(keys) =
                resource_family(self.db, self.package, self.lexical_file(), None, name)
        {
            return Some(Cow::Borrowed(keys));
        }
        value_family(self.db, self.package, self.lexical_file(), name)
            .as_deref()
            .map(Cow::Borrowed)
    }

    fn qualified(&self, module: &str, member: &str) -> Option<Vec<BodyKey>> {
        if self.compiling_resources
            && let Some(keys) = resource_family(
                self.db,
                self.package,
                self.lexical_file(),
                Some(Name::new(module)),
                Name::new(member),
            )
        {
            return Some(keys.clone());
        }
        qualified_family(
            self.db,
            self.package,
            self.lexical_file(),
            Name::new(module),
            Name::new(member),
        )
        .clone()
    }

    fn operation_role_name(&self, role: OperationRole) -> Option<Name> {
        *operation_role_name(self.db, self.package, role)
    }

    fn operation(&self, name: &str) -> Option<Candidates> {
        operation(self.db, self.package, self.lexical_file(), Name::new(name)).clone()
    }

    fn enum_shape(&self, key: ItemKey) -> Option<EnumShape> {
        enumeration(self.db, self.package, key).clone()
    }

    fn inherent_methods(&self, owner: MethodOwner, name: Name) -> Vec<BodyKey> {
        inherent_methods(self.db, self.package, self.file, owner, name).clone()
    }

    fn trait_method_names(&self, owner: ItemKey) -> Vec<Name> {
        trait_method_names(self.db, self.package, self.file, owner).clone()
    }

    fn trait_methods(&self, owner: ItemKey, name: Name) -> Vec<BodyKey> {
        trait_methods(self.db, self.package, self.file, owner, name).clone()
    }

    fn trait_parents(&self, owner: ItemKey) -> Vec<Type> {
        trait_parents(self.db, self.package, self.file, owner).clone()
    }

    fn associated_bound(&self, owner: ItemKey, name: Name) -> Option<Type> {
        associated_bound(self.db, self.package, self.file, owner, name).clone()
    }

    fn declaring_trait(&self, method: BodyKey) -> Option<Arc<crate::semantic::TraitType>> {
        // Keyed so inserting an unrelated item does not re-run bodies that only
        // observed "this method is not a trait default" (or the same trait).
        declaring_trait(self.db, self.package, method).clone()
    }

    fn opaque_bounds(&self, key: ItemKey) -> Option<&crate::semantic::Bounds> {
        opaque_bounds(self.db, self.package, key).as_ref()
    }

    fn trait_implementations(&self, receiver: &Type) -> Vec<Conformance> {
        trait_implementations(self.db, self.package, self.file, receiver.clone()).clone()
    }
}

#[salsa::tracked(returns(ref))]
fn resource_family(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    module: Option<Name>,
    name: Name,
) -> Option<Vec<BodyKey>> {
    package_scope(db, package)
        .scope
        .compile_family(file, module, name)
}

#[salsa::tracked(returns(ref))]
fn literal_targets(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Vec<BodyKey> {
    package_scope(db, package).scope.literal_targets(file, name)
}

#[salsa::tracked(returns(copy))]
fn numeric_literal(
    db: &dyn Db,
    package: PackageData,
    primitive: crate::semantic::Primitive,
) -> Option<BodyKey> {
    package_scope(db, package).scope.numeric_literal(primitive)
}

#[salsa::tracked(returns(copy))]
fn default_text_literal(db: &dyn Db, package: PackageData) -> Option<BodyKey> {
    package_scope(db, package).scope.default_text_literal()
}

#[salsa::tracked(returns(copy))]
fn default_char_literal(db: &dyn Db, package: PackageData) -> Option<BodyKey> {
    package_scope(db, package).scope.default_char_literal()
}

#[salsa::tracked(returns(copy))]
fn default_bytes_literal(db: &dyn Db, package: PackageData) -> Option<BodyKey> {
    package_scope(db, package).scope.default_bytes_literal()
}

#[salsa::tracked(returns(ref))]
fn prefixed_text_literals(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    owner: MethodOwner,
) -> Vec<BodyKey> {
    package_scope(db, package)
        .scope
        .prefixed_text_literals(file, owner)
}

#[salsa::tracked(returns(copy))]
fn reference_module_name(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    module: crate::FileId,
) -> Option<Name> {
    package_scope(db, package)
        .scope
        .reference_module_name(file, module)
}

#[salsa::tracked(returns(copy))]
fn module_reference(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    path: Name,
) -> Option<crate::FileId> {
    package_scope(db, package)
        .scope
        .module_reference(file, path)
}

#[salsa::tracked(returns(ref))]
fn attribute_family(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    name: Name,
) -> Vec<Arc<AttributeDeclarationInfo>> {
    package_scope(db, package)
        .scope
        .attribute_family(file, name)
        .to_vec()
}

#[salsa::tracked(returns(ref))]
fn attribute_names(db: &dyn Db, package: PackageData, file: usize) -> Vec<Name> {
    package_scope(db, package).scope.attribute_names(file)
}

#[salsa::tracked(returns(copy))]
fn allows_compiler_attributes(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    permission: ProjectPermission,
) -> bool {
    package_scope(db, package)
        .scope
        .allows_compiler_attributes(file, permission)
}

#[salsa::tracked(returns(copy))]
fn public_constant_reference(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    name: Name,
) -> Option<DefKey> {
    package_scope(db, package)
        .scope
        .public_constant_reference(file, name)
}

#[salsa::tracked]
fn effect_owner(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<BodyKey>,
    name: Name,
) -> Option<ItemKey> {
    let scoped = package_scope(db, package);
    let index = implementation.and_then(|key| scoped.scope.callable_position(key));
    scoped.scope.scope(file, index).effect_owner(name)
}

#[salsa::tracked(returns(ref))]
fn named_effect(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<BodyKey>,
    name: Name,
) -> Option<EffectSet> {
    let scoped = package_scope(db, package);
    let index = implementation.and_then(|key| scoped.scope.callable_position(key));
    scoped.scope.scope(file, index).effect_named(name).cloned()
}

#[salsa::tracked(returns(ref))]
fn trait_method_names(db: &dyn Db, package: PackageData, file: usize, owner: ItemKey) -> Vec<Name> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .trait_method_names(owner)
}

#[salsa::tracked(returns(ref))]
fn trait_methods(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    owner: ItemKey,
    name: Name,
) -> Vec<BodyKey> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .trait_methods(owner, name)
}

#[salsa::tracked(returns(ref))]
fn trait_parents(db: &dyn Db, package: PackageData, file: usize, owner: ItemKey) -> Vec<Type> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .trait_parents(owner)
}

#[salsa::tracked(returns(ref))]
fn associated_bound(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    owner: ItemKey,
    name: Name,
) -> Option<Type> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .associated_bound(owner, name)
}

#[salsa::tracked(returns(ref))]
fn trait_implementations(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    receiver: Type,
) -> Vec<Conformance> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .trait_implementations(&receiver)
}

#[salsa::tracked(returns(ref))]
fn declaring_trait(
    db: &dyn Db,
    package: PackageData,
    method: BodyKey,
) -> Option<Arc<crate::semantic::TraitType>> {
    package_scope(db, package).scope.declaring_trait(method)
}

#[salsa::tracked(returns(ref))]
fn verified_contracts<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Contracts {
    super::bodies::contract_proof(db, function).verified.clone()
}

#[salsa::tracked(returns(ref))]
fn callable(db: &dyn Db, package: PackageData, key: BodyKey) -> Option<FunctionInfo> {
    let scoped = package_scope(db, package);
    scoped
        .scope
        .callable(scoped.scope.callable_position(key)?)
        .cloned()
}

#[salsa::tracked(returns(ref))]
fn mutable_fields(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<Vec<bool>> {
    package_scope(db, package)
        .scope
        .scope(key.file.index(), None)
        .mutable_fields(key)
        .map(<[_]>::to_vec)
}

/// Declaring file index and per-field `pub` flags for one record.
#[salsa::tracked(returns(ref))]
fn public_fields(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<(usize, Vec<bool>)> {
    package_scope(db, package)
        .scope
        .record_by_key(key)
        .map(|record| (record.file, record.public_fields.clone()))
}

#[salsa::tracked(returns(ref))]
fn lang_type(db: &dyn Db, package: PackageData, role: LangItem) -> Option<Type> {
    package_scope(db, package).scope.lang_type(role).cloned()
}

#[salsa::tracked(returns(ref))]
fn requirement_reference(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    name: Name,
) -> Option<DefKey> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .requirement_reference(name)
}

#[salsa::tracked(returns(ref))]
fn requirement_type(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<Type> {
    package_scope(db, package)
        .scope
        .requirement_type(key)
        .cloned()
}

#[salsa::tracked(returns(ref))]
fn named_type(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<BodyKey>,
    name: Name,
) -> Option<Type> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    let index = implementation.and_then(|key| scoped.scope.callable_position(key));
    scoped
        .scope
        .scope(file, index)
        .type_named(name.as_str())
        .cloned()
}

#[salsa::tracked(returns(ref))]
fn builtin_alias(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<BodyKey>,
    name: Name,
) -> Option<BuiltinTypeInfo> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    let index = implementation.and_then(|key| scoped.scope.callable_position(key));
    scoped
        .scope
        .scope(file, index)
        .builtin_alias(name.as_str())
        .cloned()
}

#[salsa::tracked]
fn type_alias_key(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    implementation: Option<BodyKey>,
    name: Name,
) -> Option<ItemKey> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    let index = implementation.and_then(|key| scoped.scope.callable_position(key));
    scoped.scope.scope(file, index).type_alias(name.as_str())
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
fn pattern_constant(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    path: Name,
) -> Option<(DefKey, Option<Type>)> {
    package_scope(db, package)
        .scope
        .scope(file, None)
        .pattern_constant(path)
        .cloned()
}

#[salsa::tracked(returns(ref))]
fn family(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Option<Vec<BodyKey>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped
        .scope
        .scope(file, None)
        .family(name)
        .map(Cow::into_owned)
}

#[salsa::tracked(returns(ref))]
fn value_family(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    name: Name,
) -> Option<Vec<BodyKey>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped
        .scope
        .scope(file, None)
        .name(name)
        .map(Cow::into_owned)
}

#[salsa::tracked(returns(ref))]
fn qualified_family(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    module: Name,
    member: Name,
) -> Option<Vec<BodyKey>> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped
        .scope
        .scope(file, None)
        .qualified(module.as_str(), member.as_str())
}

#[salsa::tracked]
fn operation_role_name(db: &dyn Db, package: PackageData, role: OperationRole) -> Option<Name> {
    package_scope(db, package).scope.operation_role_name(role)
}

#[salsa::tracked(returns(ref))]
fn operation(db: &dyn Db, package: PackageData, file: usize, name: Name) -> Option<Candidates> {
    let scoped = package_scope(db, package);
    scoped.models.get(file)?;
    scoped.scope.scope(file, None).operation(name.as_str())
}

#[salsa::tracked(returns(ref))]
fn enumeration(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<EnumShape> {
    package_scope(db, package).scope.enum_shape(key)
}

#[salsa::tracked(returns(ref))]
fn inherent_methods(
    db: &dyn Db,
    package: PackageData,
    file: usize,
    owner: MethodOwner,
    name: Name,
) -> Vec<BodyKey> {
    let scoped = package_scope(db, package);
    if scoped.models.get(file).is_none() {
        return Vec::new();
    }
    scoped.scope.inherent_methods(file, owner, name)
}

#[salsa::tracked(returns(ref))]
fn opaque_bounds(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
) -> Option<crate::semantic::Bounds> {
    package_scope(db, package).scope.opaque_bounds(key).cloned()
}
