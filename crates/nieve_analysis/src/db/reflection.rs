//! Project only the declaration shape read by a compile-time reflection call.

use std::sync::Arc;

use nieve_base::Name;

use crate::{
    eval::{ErrorKind, REFLECTION_CYCLE_DIAGNOSTIC, Reflection, Value},
    semantic::{
        DefKey, EnumShape, ItemKey, ItemKind, LangItem, ModuleOrigin, PackageScope, Type,
        VariantShapePayload,
    },
};

use super::{Db, PackageData, attributes, bootstrap_scope, package_inputs, package_scope};

pub(super) fn inspect(
    db: &dyn Db,
    package: PackageData,
    request: Reflection,
    ty: &Type,
    item: Option<&Value>,
    from: usize,
    early: bool,
) -> Result<Arc<Value>, ErrorKind> {
    match (request, item) {
        (Reflection::Attributes, Some(Value::Type(owner))) if !early => {
            reflected_attributes(db, package, *owner, ty.clone()).clone()
        }
        (Reflection::ItemsWith, None) if !early => {
            items_with(db, package, from, ty.clone()).clone()
        }
        (Reflection::Fields | Reflection::Variants, None) => {
            reflect(db, package, request, ty.clone(), early)
                .clone()
                .ok_or(ErrorKind::InvalidReflection)
        }
        _ => Err(ErrorKind::InvalidReflection),
    }
}

#[salsa::tracked(returns(ref))]
fn reflected_attributes(
    db: &dyn Db,
    package: PackageData,
    owner: DefKey,
    ty: Type,
) -> Result<Arc<Value>, ErrorKind> {
    let inputs = package_inputs(db, package);
    let index = owner
        .defining_file(&inputs.origins)
        .ok_or(ErrorKind::InvalidReflection)?
        .index();
    let file = *inputs
        .files
        .get(index)
        .ok_or(ErrorKind::InvalidReflection)?;
    let model = attributes::declaration_attributes(db, package, file, index, owner, Some(ty));
    let mut values = Vec::new();
    if let Some(model) = model {
        if model
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code == REFLECTION_CYCLE_DIAGNOSTIC)
        {
            return Err(ErrorKind::ReflectionCycle);
        }
        values.extend(
            model
                .attribute_values
                .iter()
                .map(|(_, entry)| entry.value.clone()),
        );
    }
    Ok(Arc::new(Value::List(values)))
}

#[salsa::tracked(returns(ref))]
fn items_with(
    db: &dyn Db,
    package: PackageData,
    from: usize,
    ty: Type,
) -> Result<Arc<Value>, ErrorKind> {
    let inputs = package_inputs(db, package);
    let origin = inputs
        .origins
        .get(from)
        .ok_or(ErrorKind::InvalidReflection)?;
    let mut items = Vec::new();
    for (index, (&file, target)) in inputs.files.iter().zip(&inputs.origins).enumerate() {
        if !same_reflection_package(origin, target) {
            continue;
        }
        for &owner in &attributes::attachments(db, package, file, index).order {
            if !matches!(
                owner,
                DefKey::Item(ItemKey {
                    kind: ItemKind::Struct | ItemKind::Enum | ItemKind::Trait | ItemKind::Type,
                    ..
                }) | DefKey::BuiltinType { .. }
            ) {
                continue;
            }
            let values = reflected_attributes(db, package, owner, ty.clone())
                .as_ref()
                .map_err(Clone::clone)?;
            if matches!(values.as_ref(), Value::List(values) if !values.is_empty()) {
                items.push(Value::Type(owner));
            }
        }
    }
    Ok(Arc::new(Value::List(items)))
}

fn same_reflection_package(left: &ModuleOrigin, right: &ModuleOrigin) -> bool {
    match (left, right) {
        (
            ModuleOrigin::Package { package: left, .. },
            ModuleOrigin::Package { package: right, .. },
        ) => left.root == right.root,
        (ModuleOrigin::Host { package: left, .. }, ModuleOrigin::Host { package: right, .. }) => {
            left == right
        }
        (ModuleOrigin::Bundled(_), ModuleOrigin::Bundled(_))
        | (ModuleOrigin::Detached, ModuleOrigin::Detached) => true,
        _ => false,
    }
}

fn scope(db: &dyn Db, package: PackageData, early: bool) -> &PackageScope {
    if early {
        &bootstrap_scope(db, package).scope
    } else {
        &package_scope(db, package).scope
    }
}

#[salsa::tracked(returns(ref))]
fn fields(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
    early: bool,
) -> Option<Vec<(Name, Type)>> {
    scope(db, package, early).declared_fields(key)
}

#[salsa::tracked(returns(ref))]
fn variants(db: &dyn Db, package: PackageData, key: ItemKey, early: bool) -> Option<EnumShape> {
    scope(db, package, early).enum_shape(key)
}

#[salsa::tracked(returns(ref))]
fn layout(
    db: &dyn Db,
    package: PackageData,
    role: LangItem,
    early: bool,
) -> Option<(ItemKey, Vec<Name>)> {
    let Type::Struct(shape) = scope(db, package, early).lang_type(role)? else {
        return None;
    };
    Some((
        shape.key,
        fields(db, package, shape.key, early)
            .as_ref()?
            .iter()
            .map(|(name, _)| *name)
            .collect(),
    ))
}

fn record<const N: usize>(layout: &(ItemKey, Vec<Name>), values: [Value; N]) -> Option<Value> {
    (layout.1.len() == N).then(|| Value::Record {
        owner: layout.0,
        fields: layout.1.iter().copied().zip(values).collect(),
    })
}

#[salsa::tracked(returns(ref))]
pub(super) fn reflect(
    db: &dyn Db,
    package: PackageData,
    request: Reflection,
    ty: Type,
    early: bool,
) -> Option<Arc<Value>> {
    let field_layout = layout(db, package, LangItem::ReflectedField, early).as_ref()?;
    let field = |name: Name, member: Type, variant: Option<Name>, index: usize| {
        record(
            field_layout,
            [
                Value::String(name.to_string()),
                Value::String(member.to_string()),
                Value::Integer {
                    negative: false,
                    magnitude: index as u128,
                },
                Value::FieldRef {
                    owner: ty.clone(),
                    variant,
                    index,
                },
            ],
        )
    };
    let values = match (request, &ty) {
        (Reflection::Fields, Type::Struct(shape)) if shape.arguments.len() == shape.arity => {
            fields(db, package, shape.key, early)
                .as_ref()?
                .iter()
                .enumerate()
                .map(|(index, (name, ty))| field(*name, shape.member_type(Some(ty))?, None, index))
                .collect::<Option<_>>()?
        }
        (Reflection::Variants, Type::Enum(shape)) if shape.arguments.len() == shape.arity => {
            let variant_layout = layout(db, package, LangItem::ReflectedVariant, early).as_ref()?;
            variants(db, package, shape.key, early)
                .as_ref()?
                .variants
                .iter()
                .map(|variant| {
                    let name = variant.name?;
                    let fields = match &variant.payload {
                        VariantShapePayload::Unit => Vec::new(),
                        VariantShapePayload::Positional(ty) => {
                            vec![field(
                                Name::new("0"),
                                shape.member_type(ty.as_ref())?,
                                Some(name),
                                0,
                            )?]
                        }
                        VariantShapePayload::Named(fields) => fields
                            .iter()
                            .enumerate()
                            .map(|(index, (field_name, ty))| {
                                field(
                                    (*field_name)?,
                                    shape.member_type(ty.as_ref())?,
                                    Some(name),
                                    index,
                                )
                            })
                            .collect::<Option<_>>()?,
                    };
                    record(
                        variant_layout,
                        [Value::String(name.to_string()), Value::List(fields)],
                    )
                })
                .collect::<Option<_>>()?
        }
        _ => return None,
    };
    Some(Arc::new(Value::List(values)))
}
