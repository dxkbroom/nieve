//! Evaluated attribute values projected by semantic attachment target.

use std::sync::Arc;

use crate::semantic::{
    AttributeRetention, AttributeValue, BodyKey, DefKey, ItemKey, constant::ConstValue,
};

use super::{
    Db, PackageData, bodies, effects, file_attribute_model, items, package_inputs, package_scope,
};

#[salsa::tracked(returns(ref))]
pub(super) fn attributes_of(
    db: &dyn Db,
    package: PackageData,
    owner: DefKey,
) -> Arc<[AttributeValue]> {
    let values = checked_values(db, package, owner);
    values
        .iter()
        .cloned()
        .map(|mut value| {
            value.retention = retention(db, package, value.attribute);
            value
        })
        .collect()
}

#[salsa::tracked(returns(copy))]
fn retention(db: &dyn Db, package: PackageData, attribute: ItemKey) -> AttributeRetention {
    let scoped = package_scope(db, package);
    checked_values(db, package, DefKey::Item(attribute))
        .iter()
        .filter(|value| {
            scoped
                .scope
                .attribute_role(value.attribute)
                .is_some_and(|role| role == "attribute_retention")
        })
        .find_map(|value| {
            let ConstValue::Record { fields, .. } = &value.value else {
                return None;
            };
            let [(_, ConstValue::Variant { name, .. } | ConstValue::TypedVariant { name, .. })] =
                fields.as_slice()
            else {
                return None;
            };
            Some(if *name == "Runtime" {
                AttributeRetention::Runtime
            } else {
                AttributeRetention::Compile
            })
        })
        .unwrap_or_default()
}

#[salsa::tracked(returns(ref))]
fn checked_values(db: &dyn Db, package: PackageData, owner: DefKey) -> Arc<[AttributeValue]> {
    let inputs = package_inputs(db, package);
    let Some(index) = owner
        .defining_file(&inputs.origins)
        .map(crate::FileId::index)
    else {
        return Arc::default();
    };
    let Some(&file) = inputs.files.get(index) else {
        return Arc::default();
    };
    let mut values = Vec::new();
    let collect = |values: &mut Vec<_>, model: &crate::semantic::SemanticModel| {
        values.extend(
            model
                .attribute_values
                .iter()
                .filter(|(target, _)| *target == owner)
                .map(|(_, value)| value.clone()),
        );
    };
    if let DefKey::AttributeSite {
        owner: body @ BodyKey::Function(_),
        ..
    } = owner
    {
        if let Some(function) = effects::function_for_body(db, package, body)
            && let Some(model) = bodies::body_projected_model(db, function)
        {
            collect(&mut values, model);
        }
    } else {
        collect(&mut values, &package_scope(db, package).models[index]);
        collect(&mut values, file_attribute_model(db, package, file, index));
    }
    if !values.is_empty() {
        let spans = items::item_span_map(db, file);
        for value in &mut values {
            value.span = spans.absolute(value.span.start)..spans.absolute(value.span.end);
        }
        values.sort_by_key(|value| value.span.start);
    }
    values.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nieve_base::VfsPath;
    use salsa::{Durability, Setter};

    use crate::db::{Database, PackageKind, SourceFile, file_diagnostics, file_model, load_core};

    #[test]
    fn projects_bound_arguments_and_returned_values_with_retention() {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let source =
            include_str!("../../../../examples/semantics/valid/stored_attribute_values.nv");
        let file = SourceFile::parsed(
            &db,
            VfsPath::in_memory("/attributes/source.nv"),
            source.into(),
            Durability::LOW,
        );
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/attributes"),
            PackageKind::Detached,
            None,
            vec![file],
        );
        config.set_packages(&mut db).to(vec![package]);
        let diagnostics = file_diagnostics(&db, package, file).as_ref().unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let model = file_model(&db, package, file).as_ref().unwrap();
        let (owner, _) = model
            .occurrence_at(source.find("reserve").unwrap())
            .unwrap();
        let [capacity, limit] = attributes_of(&db, package, owner).as_ref() else {
            panic!("expected both applications");
        };
        assert_eq!(&source[capacity.span.clone()], "capacity");
        assert_eq!(capacity.retention, AttributeRetention::Compile);
        assert_eq!(&source[limit.span.clone()], "limit");
        assert_eq!(limit.retention, AttributeRetention::Runtime);
        let integer = |magnitude| ConstValue::Integer {
            negative: false,
            magnitude,
        };
        let ConstValue::Record { owner, fields } = &capacity.value else {
            panic!("expected a record of bound arguments");
        };
        assert_eq!(*owner, capacity.attribute);
        assert_eq!(
            fields,
            &[
                (nieve_base::Name::new("base"), integer(4)),
                (nieve_base::Name::new("extra"), integer(5))
            ]
        );
        assert!(matches!(&limit.value, ConstValue::Record { owner, fields }
            if owner.name == "Capacity"
                && matches!(fields.as_slice(), [(name, value)] if *name == "size" && *value == integer(5))));
    }
}
