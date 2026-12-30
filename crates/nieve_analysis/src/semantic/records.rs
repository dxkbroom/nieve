use std::{
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
    sync::Arc,
};

use super::{
    constant::ConstValue,
    def_key::{ItemKey, ItemKind},
    model::{Declaration, DefKey, Parameter, SemanticModel, SymbolKind},
    module::{Modules, normalize},
    source_text::{Input, SourceText},
    types::{NominalType, TraitType, Type},
};
use crate::Code;
use crate::ast::{Enum, EnumPayload, Struct};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct TypeScope {
    pub(super) contracts: Arc<super::contracts::Schema>,
    names: HashMap<String, Type>,
    /// User `type` aliases kept by name so uses can point at the declaration after expansion.
    pub(super) aliases: HashMap<String, ItemKey>,
    pub(super) effect_owners: HashMap<nieve_base::Name, ItemKey>,
    pub(super) effects: HashMap<nieve_base::Name, super::types::EffectSet>,
    pub(super) builtin_aliases: HashMap<String, super::builtins::BuiltinTypeInfo>,
}

pub(crate) trait TypeLookup {
    fn contract_schema(&self) -> &super::contracts::Schema;
    fn type_named(&self, name: &str) -> Option<&Type>;
    fn type_alias(&self, name: &str) -> Option<ItemKey>;
    fn builtin_alias(&self, name: &str) -> Option<&super::BuiltinTypeInfo>;
    fn effect_owner(&self, _name: nieve_base::Name) -> Option<ItemKey> {
        None
    }
    fn effect_named(&self, _name: nieve_base::Name) -> Option<&super::types::EffectSet> {
        None
    }
    fn requirement_key(&self, _name: nieve_base::Name) -> Option<ItemKey> {
        None
    }
}

impl TypeLookup for TypeScope {
    fn contract_schema(&self) -> &super::contracts::Schema {
        &self.contracts
    }

    fn effect_owner(&self, name: nieve_base::Name) -> Option<ItemKey> {
        self.effect_owners.get(&name).copied()
    }
    fn effect_named(&self, name: nieve_base::Name) -> Option<&super::types::EffectSet> {
        self.effects.get(&name)
    }

    fn type_named(&self, name: &str) -> Option<&Type> {
        self.names.get(name)
    }

    fn type_alias(&self, name: &str) -> Option<ItemKey> {
        self.aliases.get(name).copied()
    }

    fn builtin_alias(&self, name: &str) -> Option<&super::BuiltinTypeInfo> {
        self.builtin_aliases.get(name)
    }
}

impl Deref for TypeScope {
    type Target = HashMap<String, Type>;
    fn deref(&self) -> &Self::Target {
        &self.names
    }
}
impl DerefMut for TypeScope {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.names
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub file: usize,
    pub ordinal: usize,
    pub key: ItemKey,
    pub declaration: std::sync::Arc<Struct>,
    pub ty: Type,
    pub builder: usize,
    pub mutable_fields: Vec<bool>,
    pub public_fields: Vec<bool>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Enumeration {
    pub file: usize,
    pub key: ItemKey,
    pub declaration: std::sync::Arc<Enum>,
    pub ty: Type,
    pub payloads: Vec<ResolvedPayload>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ResolvedPayload {
    Unit,
    Positional(Option<Type>),
    Named(Vec<Option<Type>>),
}

/// The variants of one enum, cloned so a body can depend on that enum without the rest of the
/// package scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnumShape {
    pub key: ItemKey,
    pub arity: usize,
    pub type_parameters: Vec<nieve_base::Name>,
    pub variants: Vec<VariantShape>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VariantShape {
    pub name: Option<nieve_base::Name>,
    pub payload: VariantShapePayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VariantShapePayload {
    Unit,
    Positional(Option<Type>),
    Named(Vec<(Option<nieve_base::Name>, Option<Type>)>),
}

impl Enumeration {
    pub(crate) fn shape(&self) -> EnumShape {
        EnumShape {
            key: self.key,
            arity: self.declaration.type_parameters.len(),
            type_parameters: self
                .declaration
                .type_parameters
                .iter()
                .map(|parameter| parameter.text)
                .collect(),
            variants: self
                .declaration
                .variants
                .iter()
                .zip(&self.payloads)
                .map(|(variant, payload)| VariantShape {
                    name: variant.name.as_ref().map(|name| name.text),
                    payload: match (payload, &variant.payload) {
                        (ResolvedPayload::Unit, _) => VariantShapePayload::Unit,
                        (ResolvedPayload::Positional(ty), _) => {
                            VariantShapePayload::Positional(ty.clone())
                        }
                        (ResolvedPayload::Named(types), crate::ast::EnumPayload::Named(fields)) => {
                            VariantShapePayload::Named(
                                fields
                                    .iter()
                                    .zip(types)
                                    .map(|(field, ty)| {
                                        (field.name.as_ref().map(|name| name.text), ty.clone())
                                    })
                                    .collect(),
                            )
                        }
                        (ResolvedPayload::Named(types), _) => VariantShapePayload::Named(
                            types.iter().cloned().map(|ty| (None, ty)).collect(),
                        ),
                    },
                })
                .collect(),
        }
    }
}

pub(super) fn collect(
    files: &[Input<'_>],
    modules: &Modules,
    models: &mut [SemanticModel],
) -> CollectedTypes {
    let mut records = Vec::new();
    let mut enumerations = Vec::new();
    let mut positions = HashMap::new();
    let mut enum_positions = HashMap::new();
    let contracts = Arc::new(super::contracts::Schema::new(
        files.iter().enumerate().filter_map(|(file, (ast, _))| {
            if !modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems) {
                return None;
            }
            Some((
                file,
                modules.names[file].as_deref()?.strip_prefix("nv::")?,
                *ast,
            ))
        }),
    ));
    let mut scopes: Vec<_> = (0..files.len())
        .map(|file| TypeScope {
            contracts: contracts.visible_in(modules, file),
            ..TypeScope::default()
        })
        .collect();
    for (file, (ast, source)) in files.iter().enumerate() {
        for (ordinal, declaration) in ast.structs.iter().enumerate() {
            let Some(name) = &declaration.name else {
                continue;
            };
            if scopes[file].contains_key(name.text.as_str()) {
                models[file]
                    .diagnostics
                    .push(Code::DuplicateType.diagnostic(
                        format!("type `{}` is already declared", name.text),
                        name.span.clone(),
                    ));
                continue;
            }
            let key = ItemKey::new(file, ItemKind::Struct, name.text, 0);
            positions.insert(key, records.len());
            let ty = Type::record(key, declaration.type_parameters.len());
            scopes[file].insert(name.text.to_string(), ty.clone());
            let visibility = if declaration.public { "pub " } else { "" };
            let header = source
                .get(name.span.start..declaration.span.end)
                .and_then(|text| text.split_once('{').map(|(header, _)| header.trim_end()))
                .unwrap_or(name.text.as_str());
            let mut signature = format!("{visibility}struct {header} {{");
            for field in &declaration.fields {
                if let Some(text) = source.get(field.span.clone()) {
                    signature.push_str("\n    ");
                    signature.push_str(text);
                    signature.push(',');
                }
            }
            if !declaration.fields.is_empty() {
                signature.push('\n');
            }
            signature.push('}');
            models[file].declarations.push(Declaration {
                id: DefKey::Item(key),
                span: name.span.clone(),
                signature: signature.into(),
                kind: SymbolKind::Struct,
            });
            records.push(Record {
                file,
                ordinal,
                key,
                declaration: std::sync::Arc::new(declaration.clone()),
                ty,
                builder: 0,
                mutable_fields: declaration
                    .fields
                    .iter()
                    .map(|field| field.mutable)
                    .collect(),
                public_fields: declaration
                    .fields
                    .iter()
                    .map(|field| field.public)
                    .collect(),
            });
        }
        for declaration in &ast.enums {
            let Some(name) = &declaration.name else {
                continue;
            };
            if scopes[file].contains_key(name.text.as_str()) {
                models[file]
                    .diagnostics
                    .push(Code::DuplicateType.diagnostic(
                        format!("type `{}` is already declared", name.text),
                        name.span.clone(),
                    ));
                continue;
            }
            let key = ItemKey::new(file, ItemKind::Enum, name.text, 0);
            enum_positions.insert(key, enumerations.len());
            let ty = Type::Enum(Arc::new(NominalType {
                key,
                arity: declaration.type_parameters.len(),
                arguments: Arc::from([]),
            }));
            scopes[file].insert(name.text.to_string(), ty.clone());
            let visibility = if declaration.public { "pub " } else { "" };
            let parameters = if declaration.type_parameters.is_empty() {
                String::new()
            } else {
                format!(
                    "<{}>",
                    declaration
                        .type_parameters
                        .iter()
                        .map(|parameter| parameter.text.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let mut signature = format!("{visibility}enum {}{parameters} {{", name.text);
            for variant in &declaration.variants {
                if let Some(text) = source.get(variant.span.clone()) {
                    signature.push_str("\n    ");
                    signature.push_str(text);
                    signature.push(',');
                }
            }
            if !declaration.variants.is_empty() {
                signature.push('\n');
            }
            signature.push('}');
            models[file].declarations.push(Declaration {
                id: DefKey::Item(key),
                span: name.span.clone(),
                signature: signature.into(),
                kind: SymbolKind::Enum,
            });
            let mut seen = HashSet::new();
            for variant in &declaration.variants {
                let Some(variant_name) = &variant.name else {
                    continue;
                };
                if !seen.insert(variant_name.text) {
                    models[file]
                        .diagnostics
                        .push(Code::DuplicateVariant.diagnostic(
                            format!("variant `{}` is already declared", variant_name.text),
                            variant_name.span.clone(),
                        ));
                    continue;
                }
                if let Some(signature) = source.get(variant_name.span.start..variant.span.end) {
                    models[file].declarations.push(Declaration {
                        id: DefKey::Variant {
                            owner: key,
                            name: variant_name.text,
                        },
                        span: variant_name.span.clone(),
                        signature: format!("{}::{signature}", name.text).into(),
                        kind: SymbolKind::Enum,
                    });
                }
                if let crate::ast::EnumPayload::Named(fields) = &variant.payload {
                    let mut labels = HashSet::new();
                    for field in fields {
                        let Some(label) = &field.name else { continue };
                        if labels.insert(label.text)
                            && let Some(signature) = source.get(field.span.clone())
                        {
                            models[file].declarations.push(Declaration {
                                id: DefKey::VariantField {
                                    owner: key,
                                    variant: variant_name.text,
                                    name: label.text,
                                },
                                span: label.span.clone(),
                                signature: signature.to_owned().into(),
                                kind: SymbolKind::Field,
                            });
                        }
                    }
                }
            }
            enumerations.push(Enumeration {
                file,
                key,
                declaration: std::sync::Arc::new(declaration.clone()),
                ty,
                payloads: Vec::new(),
            });
        }
    }
    for (file, (ast, source)) in files.iter().enumerate() {
        for declaration in &ast.traits {
            let name = declaration.name.text;
            if scopes[file].contains_key(name.as_str()) {
                models[file].report(
                    Code::DuplicateType,
                    format!("type `{name}` is already declared"),
                    declaration.name.span.clone(),
                );
                continue;
            }
            let key = ItemKey::new(file, ItemKind::Trait, name, 0);
            let ty = Type::Trait(Arc::new(TraitType {
                key,
                public: declaration.public,
                // A bare storage name means the declaring module's type, not whatever the same
                // spelling names where a literal is written.
                default_storage: modules
                    .type_attribute(&declaration.annotations, super::lang::Role::DefaultStorage)
                    .map(|path| match &modules.names[file] {
                        Some(module) if !path.as_str().contains("::") => {
                            nieve_base::Name::new(&format!("{module}::{path}"))
                        }
                        _ => path,
                    }),
                arity: declaration.type_parameters.len(),
                arguments: Vec::new(),
                type_slots: declaration
                    .associated_types
                    .iter()
                    .map(|(name, _)| name.text)
                    .collect(),
                effect_slots: declaration
                    .associated_effects
                    .iter()
                    .map(|effect| effect.text)
                    .collect(),
                associated_types: Vec::new(),
                associated_effects: Vec::new(),
            }));
            scopes[file].insert(name.to_string(), ty);
            let signature = source.get(declaration.span.clone()).unwrap_or_default();
            models[file].declarations.push(Declaration {
                id: DefKey::Item(key),
                span: declaration.name.span.clone(),
                signature: signature.to_owned().into(),
                kind: SymbolKind::Trait,
            });
            for effect in &declaration.associated_effects {
                models[file].declarations.push(Declaration {
                    id: DefKey::AssociatedEffect {
                        owner: key,
                        name: effect.text,
                    },
                    span: effect.span.clone(),
                    signature: format!("effect {}::{}", key.name, effect.text).into(),
                    kind: SymbolKind::Reference,
                });
            }
        }
    }
    let mut exports = scopes.clone();
    for (file, (ast, source)) in files.iter().enumerate() {
        if !modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems) {
            continue;
        }
        for item in &ast.types {
            if item.target.is_some()
                || scopes[file].contains_key(item.name.text.as_str())
                || super::core::annotation(&item.annotations, "compiler::primitive").is_some()
            {
                continue;
            }
            let role = super::lang::role_of(&item.annotations);
            let key = ItemKey::new(file, ItemKind::Type, item.name.text, 0);
            let ty = if let Some(kind) = role.and_then(super::lang::ReferenceKind::from_role) {
                if !item.parameters.is_empty() {
                    continue;
                }
                Type::EntityRef(kind, key)
            } else if !item.parameters.is_empty()
                || role.is_some_and(super::lang::LangItem::is_opaque)
                // A bundled `pub type Name;` is an opaque type whose values only intrinsics make.
                || modules.core_module(file).is_some()
            {
                Type::opaque(key, item.parameters.len())
            } else {
                continue;
            };
            if modules.core_module(file).is_none() {
                let tail = source.tail(item.name.span.start).unwrap_or_default();
                let header = tail
                    .split_once(';')
                    .map_or(tail, |(header, _)| header)
                    .trim_end();
                let visibility = if item.public { "pub " } else { "" };
                models[file].declarations.push(Declaration {
                    id: DefKey::Item(key),
                    span: item.name.span.clone(),
                    signature: format!("{visibility}type {header};").into(),
                    kind: SymbolKind::TypeAlias,
                });
            }
            let name = item.name.text.to_string();
            scopes[file].aliases.insert(name.clone(), key);
            scopes[file].insert(name.clone(), ty.clone());
            if item.public {
                exports[file].aliases.insert(name.clone(), key);
                exports[file].insert(name, ty);
            }
        }
    }
    for (file, (ast, source)) in files.iter().enumerate() {
        if modules.core_module(file).is_some() {
            continue;
        }
        for declaration in &ast.types {
            let Some(target) = &declaration.target else {
                if modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems)
                    && matches!(
                        scopes[file].get(declaration.name.text.as_str()),
                        Some(Type::Opaque(_) | Type::EntityRef(..))
                    )
                {
                    continue;
                }
                models[file]
                    .diagnostics
                    .push(Code::TypeDeclaration.diagnostic(
                        "a type alias needs a right-hand type",
                        declaration.name.span.clone(),
                    ));
                continue;
            };
            if scopes[file].contains_key(declaration.name.text.as_str()) {
                models[file]
                    .diagnostics
                    .push(Code::DuplicateType.diagnostic(
                        format!("type `{}` is already declared", declaration.name.text),
                        declaration.name.span.clone(),
                    ));
                continue;
            }
            let Some(ty) = models[file].resolve_type(target, &[], None, &scopes[file]) else {
                continue;
            };
            let key = ItemKey::new(file, ItemKind::Type, declaration.name.text, 0);
            let visibility = if declaration.public { "pub " } else { "" };
            let header = source.tail(declaration.name.span.start).unwrap_or_default();
            let header = header
                .split_once(';')
                .map_or(header, |(header, _)| header)
                .trim_end();
            models[file].declarations.push(Declaration {
                id: DefKey::Item(key),
                span: declaration.name.span.clone(),
                signature: format!("{visibility}type {header}").into(),
                kind: SymbolKind::TypeAlias,
            });
            scopes[file]
                .aliases
                .insert(declaration.name.text.to_string(), key);
            scopes[file].insert(declaration.name.text.to_string(), ty.clone());
            if declaration.public {
                exports[file]
                    .aliases
                    .insert(declaration.name.text.to_string(), key);
                exports[file].insert(declaration.name.text.to_string(), ty);
            }
        }
    }
    let select_type = |target: usize, name: nieve_base::Name, core: &super::CoreTypes| {
        let scope = &exports[target];
        let local = name.as_str();
        if let Some(ty) = scope.get(local) {
            if nominal_item(ty).is_some()
                && !nominal_is_public(ty, &records, &enumerations, &positions, &enum_positions)
            {
                return Err((Code::PrivateMember, "is private"));
            }
            return Ok(ScopedType::Declared {
                ty: ty.clone(),
                alias: scope.aliases.get(local).copied(),
            });
        }
        if modules.core_module(target).is_some()
            && let Some(module) = &modules.names[target]
            && let Some(info) = core.info(&format!("{module}::{name}"))
        {
            return Ok(ScopedType::Builtin(info.clone()));
        }
        Err((Code::UnknownMember, "is absent from this module"))
    };
    for (file, selections) in modules.selections.iter().enumerate() {
        let model = &mut models[file];
        for import in selections.imports.iter().filter(|import| import.types) {
            let Some(target) = import.target else {
                model.diagnostics.push(modules.unresolved_import(
                    file,
                    &normalize(import.module.text.as_str()),
                    import.module.span.clone(),
                ));
                continue;
            };
            let mut values = Vec::with_capacity(import.members.len());
            for member in &import.members {
                let local = member.text.as_str();
                match select_type(target, member.text, &model.core) {
                    Ok(selected) if !selected.conflicts(&scopes[file], local) => {
                        values.extend(selected.reference(member, model));
                        selected.bind(&mut scopes[file], local);
                    }
                    result => {
                        let (code, message) = result
                            .err()
                            .unwrap_or((Code::ImportConflict, "is already in scope"));
                        model.report(
                            code,
                            format!("type `{local}` {message}"),
                            member.span.clone(),
                        );
                    }
                }
            }
            if values.len() == import.members.len() {
                import.store(file, model, ConstValue::List(values));
            }
        }
    }
    for (file, scope) in scopes.iter_mut().enumerate() {
        for (alias, &target) in &modules.aliases[file] {
            if let Some(name) = modules.names[target]
                .as_deref()
                .filter(|_| modules.core_module(target).is_some())
            {
                for declaration in &files[target].0.types {
                    let local = declaration.name.text;
                    if let Some(info) = models[file].core.info(&format!("{name}::{local}")) {
                        scope
                            .builtin_aliases
                            .insert(format!("{alias}::{local}"), info.clone());
                    }
                }
            }
        }
        for (target, types) in exports.iter().enumerate() {
            if !modules.can_access(file, target) {
                continue;
            }
            for (name, ty) in types.iter() {
                if nominal_item(ty).is_some()
                    && target != file
                    && !nominal_is_public(ty, &records, &enumerations, &positions, &enum_positions)
                {
                    continue;
                }
                let alias_key = types.aliases.get(name).copied();
                for (alias, &index) in &modules.aliases[file] {
                    if index == target {
                        let qualified = format!("{alias}::{name}");
                        if let Some(key) = alias_key {
                            scope.aliases.insert(qualified.clone(), key);
                        }
                        scope.insert(qualified, ty.clone());
                    }
                }
                if let Some(path) = &modules.names[target] {
                    let insert = |scope: &mut TypeScope, qualified: String| {
                        if let Some(key) = alias_key {
                            scope.aliases.insert(qualified.clone(), key);
                        }
                        scope.insert(qualified, ty.clone());
                    };
                    insert(scope, format!("{path}::{name}"));
                    for (offset, _) in path.match_indices("::") {
                        let local = &path[offset + 2..];
                        if modules.resolve(file, local) == Some(target) {
                            insert(scope, format!("{local}::{name}"));
                        }
                    }
                }
            }
        }
    }
    if let Some(prelude) = modules.prelude() {
        let model = &mut models[prelude];
        for export in modules.selections[prelude]
            .exports
            .iter()
            .filter(|export| export.types)
        {
            let Some(target) = export.target else {
                continue;
            };
            let mut values = Vec::with_capacity(export.members.len());
            for member in &export.members {
                let Ok(selected) = select_type(target, member.text, &model.core) else {
                    continue;
                };
                values.extend(selected.reference(member, model));
                for scope in &mut scopes {
                    let local = member.text.as_str();
                    if !selected.conflicts(scope, local) {
                        selected.bind(scope, local);
                    }
                }
            }
            if values.len() == export.members.len() {
                export.store(prelude, model, ConstValue::List(values));
            }
        }
    }
    CollectedTypes {
        records,
        enumerations,
        scopes,
        positions,
        enum_positions,
    }
}

/// A type selector is resolved in its source module before it can change the importing scope.
enum ScopedType {
    Builtin(super::BuiltinTypeInfo),
    Declared { ty: Type, alias: Option<ItemKey> },
}

impl ScopedType {
    fn conflicts(&self, scope: &TypeScope, name: &str) -> bool {
        scope.contains_key(name)
            || matches!(self, Self::Builtin(_)) && scope.builtin_aliases.contains_key(name)
    }

    fn bind(&self, scope: &mut TypeScope, name: &str) {
        match self {
            Self::Builtin(info) => {
                scope.builtin_aliases.insert(name.to_owned(), info.clone());
            }
            Self::Declared { ty, alias } => {
                if let Some(alias) = alias {
                    scope.aliases.insert(name.to_owned(), *alias);
                }
                scope.insert(name.to_owned(), ty.clone());
            }
        }
    }

    fn reference(
        &self,
        member: &crate::ast::Text,
        model: &mut SemanticModel,
    ) -> Option<ConstValue> {
        let (target, kind) = match self {
            Self::Builtin(info) => (
                DefKey::BuiltinType {
                    module: info.module,
                    declaration: info.declaration,
                },
                SymbolKind::BuiltinType,
            ),
            Self::Declared {
                alias: Some(alias), ..
            } => (DefKey::Item(*alias), SymbolKind::TypeAlias),
            Self::Declared { ty, alias: None } => {
                let (key, kind) = nominal_item(ty)?;
                (DefKey::Item(key), kind)
            }
        };
        model.references.push(super::model::Reference {
            span: member.span.clone(),
            target,
            kind,
        });
        Some(ConstValue::Type(target))
    }
}

pub(super) struct CollectedTypes {
    pub records: Vec<Record>,
    pub enumerations: Vec<Enumeration>,
    pub scopes: Vec<TypeScope>,
    pub positions: HashMap<ItemKey, usize>,
    pub enum_positions: HashMap<ItemKey, usize>,
}

fn nominal_item(ty: &Type) -> Option<(ItemKey, SymbolKind)> {
    match ty {
        Type::Struct(shape) => Some((shape.key, SymbolKind::Struct)),
        Type::Enum(enumeration) => Some((enumeration.key, SymbolKind::Enum)),
        Type::Trait(trait_type) => Some((trait_type.key, SymbolKind::Trait)),
        _ => None,
    }
}

fn nominal_is_public(
    ty: &Type,
    records: &[Record],
    enumerations: &[Enumeration],
    positions: &HashMap<ItemKey, usize>,
    enum_positions: &HashMap<ItemKey, usize>,
) -> bool {
    match ty {
        Type::Struct(shape) => records[positions[&shape.key]].declaration.public,
        Type::Enum(enumeration) => {
            enumerations[enum_positions[&enumeration.key]]
                .declaration
                .public
        }
        Type::Trait(trait_type) => trait_type.public,
        _ => false,
    }
}

pub(super) fn resolve_payloads(
    enumerations: &mut [Enumeration],
    scopes: &[TypeScope],
    models: &mut [SemanticModel],
) {
    for enumeration in enumerations {
        let parameters: Vec<_> = enumeration
            .declaration
            .type_parameters
            .iter()
            .map(|parameter| parameter.text)
            .collect();
        let owner = super::def_key::FunctionKey {
            attribute: false,
            file: enumeration.key.file,
            name: enumeration.key.name,
            overload: 0,
        };
        let model = &mut models[enumeration.file];
        let scope = &scopes[enumeration.file];
        enumeration.payloads = enumeration
            .declaration
            .variants
            .iter()
            .map(|variant| match &variant.payload {
                EnumPayload::Unit => ResolvedPayload::Unit,
                EnumPayload::Positional(ty) => ResolvedPayload::Positional(
                    ty.as_ref()
                        .and_then(|ty| model.resolve_type(ty, &parameters, Some(owner), scope)),
                ),
                EnumPayload::Named(fields) => ResolvedPayload::Named(
                    fields
                        .iter()
                        .map(|field| {
                            field.ty.as_ref().and_then(|ty| {
                                model.resolve_type(ty, &parameters, Some(owner), scope)
                            })
                        })
                        .collect(),
                ),
            })
            .collect();
    }
}

pub(super) fn register_fields(
    record: &Record,
    scope: &TypeScope,
    model: &mut SemanticModel,
    source: SourceText<'_>,
) -> (Vec<nieve_base::Name>, Vec<Parameter>) {
    let mut seen = HashSet::new();
    let binder = record.key.struct_binder();
    let type_parameters: Vec<_> = record
        .declaration
        .type_parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            if !seen.insert(parameter.text) {
                model.report(
                    Code::DuplicateTypeParameter,
                    format!(
                        "type parameter `{}` is declared more than once",
                        parameter.text
                    ),
                    parameter.span.clone(),
                );
            }
            model.declarations.push(Declaration {
                id: DefKey::TypeParameter {
                    owner: binder,
                    index,
                },
                span: parameter.span.clone(),
                signature: format!("type parameter {}", parameter.text).into(),
                kind: SymbolKind::TypeParameter,
            });
            parameter.text
        })
        .collect();
    let mut seen = HashSet::new();
    let parameters = record
        .declaration
        .fields
        .iter()
        .enumerate()
        .map(|(field, item)| {
            let label = item.name.as_ref().map(|name| name.text);
            let ty = item
                .ty
                .as_ref()
                .and_then(|ty| model.resolve_type(ty, &type_parameters, Some(binder), scope));
            let field_id = DefKey::Field {
                owner: record.key,
                index: field,
            };
            if let Some(name) = &item.name {
                if !seen.insert(name.text) {
                    model.diagnostics.push(Code::DuplicateField.diagnostic(
                        format!("field `{}` is already declared", name.text),
                        name.span.clone(),
                    ));
                }
                let kind = if item.mutable { "var" } else { "let" };
                let ty = ty.as_ref().map(|ty| ty.to_string()).unwrap_or_default();
                model.declarations.push(Declaration {
                    id: field_id,
                    span: name.span.clone(),
                    signature: format!("{kind} {}: {ty}", name.text).into(),
                    kind: SymbolKind::Field,
                });
            }
            Parameter {
                mutable: false,
                binding: None,
                binding_id: None,
                label,
                label_id: item.name.as_ref().map(|_| field_id),
                ty,
                signature_prefix: item
                    .name
                    .as_ref()
                    .zip(item.ty.as_ref())
                    .and_then(|(name, ty)| source.get(name.span.start..ty.span.start))
                    .unwrap_or_default()
                    .to_owned(),
                signature_suffix: item
                    .ty
                    .as_ref()
                    .and_then(|ty| source.get(ty.span.end..item.span.end))
                    .unwrap_or_default()
                    .to_owned(),
                has_default: item.default.is_some(),
                default_type: std::sync::Mutex::new(None),
            }
        })
        .collect();
    (type_parameters, parameters)
}
