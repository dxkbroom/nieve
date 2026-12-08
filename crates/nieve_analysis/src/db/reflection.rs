//! Project only the declaration shape read by a compile-time reflection call.

use std::sync::Arc;

use nieve_base::Name;

use crate::{
    eval::{Reflection, Value},
    semantic::{EnumShape, ItemKey, LangItem, PackageScope, Type, VariantShapePayload},
};

use super::{Db, PackageData, bootstrap_scope, package_scope};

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
