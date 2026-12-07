use std::{
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
    sync::Arc,
};

use super::{
    def_key::{BodyKey, ItemKey, ItemKind},
    model::{Declaration, DefKey, FunctionInfo, Parameter, SemanticModel, SymbolKind},
    module::{Modules, normalize},
    source_text::{Input, SourceText},
    types::{NominalType, TraitType, Type},
};
use crate::{
    Diagnostic,
    ast::{Enum, EnumPayload, Struct},
};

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
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::duplicate_type",
                    message: format!("type `{}` is already declared", name.text),
                    span: name.span.clone(),
                });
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
            });
        }
        for declaration in &ast.enums {
            let Some(name) = &declaration.name else {
                continue;
            };
            if scopes[file].contains_key(name.text.as_str()) {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::duplicate_type",
                    message: format!("type `{}` is already declared", name.text),
                    span: name.span.clone(),
                });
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
                    models[file].diagnostics.push(Diagnostic {
                        code: "nv::semantic::duplicate_variant",
                        message: format!("variant `{}` is already declared", variant_name.text),
                        span: variant_name.span.clone(),
                    });
                    continue;
                }
                if let Some(signature) = source.get(variant.span.clone()) {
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
                    "nv::semantic::duplicate_type",
                    format!("type `{name}` is already declared"),
                    declaration.name.span.clone(),
                );
                continue;
            }
            let key = ItemKey::new(file, ItemKind::Trait, name, 0);
            let ty = Type::Trait(Arc::new(TraitType {
                key,
                public: declaration.public,
                default_storage: modules.default_storage(&declaration.annotations),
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
    for (file, (ast, _)) in files.iter().enumerate() {
        if !modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems) {
            continue;
        }
        for item in &ast.types {
            let Some(role) = super::core::annotation(&item.annotations, super::lang::ATTRIBUTE)
            else {
                continue;
            };
            let key = ItemKey::new(file, ItemKind::Type, item.name.text, 0);
            let ty = if let Some(kind) = super::lang::ReferenceKind::parse(role) {
                Type::EntityRef(kind, key)
            } else if role == super::lang::LangItem::ContractTypeTest.name() {
                Type::Opaque(key)
            } else {
                continue;
            };
            if item.target.is_some()
                || !item.parameters.is_empty()
                || scopes[file].contains_key(item.name.text.as_str())
            {
                continue;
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
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::type_declaration",
                    message: "a type alias needs a right-hand type".into(),
                    span: declaration.name.span.clone(),
                });
                continue;
            };
            if scopes[file].contains_key(declaration.name.text.as_str()) {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::duplicate_type",
                    message: format!("type `{}` is already declared", declaration.name.text),
                    span: declaration.name.span.clone(),
                });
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
    for (file, selections) in modules.selections.iter().enumerate() {
        for import in selections.imports.iter().filter(|import| import.types) {
            let path = normalize(import.module.text.as_str());
            let Some(target) = import.target else {
                models[file].diagnostics.push(modules.unresolved_import(
                    file,
                    &path,
                    import.module.span.clone(),
                ));
                continue;
            };
            let bundled_module = modules.names[target]
                .as_deref()
                .filter(|_| modules.core_module(target).is_some());
            for member in &import.members {
                let ty = exports[target].get(member.text.as_str()).cloned();
                let bundled = bundled_module
                    .filter(|_| ty.is_none())
                    .and_then(|module| {
                        models[file]
                            .core
                            .info(&format!("{module}::{}", member.text))
                    })
                    .cloned();
                if let Some(info) = bundled {
                    let local = member.text.as_str();
                    if scopes[file].contains_key(local)
                        || scopes[file].builtin_aliases.contains_key(local)
                    {
                        models[file].diagnostics.push(Diagnostic {
                            code: "nv::semantic::import_conflict",
                            message: format!("type `{}` is already in scope", member.text),
                            span: member.span.clone(),
                        });
                        continue;
                    }
                    models[file].references.push(super::model::Reference {
                        span: member.span.clone(),
                        target: DefKey::BuiltinType {
                            module: info.module,
                            declaration: info.declaration,
                        },
                        kind: SymbolKind::BuiltinType,
                    });
                    scopes[file].builtin_aliases.insert(local.to_owned(), info);
                    continue;
                }
                let error = match &ty {
                    Some(imported)
                        if nominal_item(imported).is_some()
                            && !nominal_is_public(
                                imported,
                                &records,
                                &enumerations,
                                &positions,
                                &enum_positions,
                            ) =>
                    {
                        Some(("nv::semantic::private_member", "is private"))
                    }
                    Some(_) if scopes[file].contains_key(member.text.as_str()) => {
                        Some(("nv::semantic::import_conflict", "is already in scope"))
                    }
                    None => Some(("nv::semantic::unknown_member", "is absent from this module")),
                    _ => None,
                };
                if let Some((code, message)) = error {
                    models[file].diagnostics.push(Diagnostic {
                        code,
                        message: format!("type `{}` {message}", member.text),
                        span: member.span.clone(),
                    });
                } else if let Some(imported) = ty {
                    if let Some((key, kind)) = nominal_item(&imported) {
                        scopes[file].insert(member.text.to_string(), imported);
                        models[file].references.push(super::model::Reference {
                            span: member.span.clone(),
                            target: DefKey::Item(key),
                            kind,
                        });
                    } else if let Some(key) = exports[target].aliases.get(member.text.as_str()) {
                        scopes[file].aliases.insert(member.text.to_string(), *key);
                        scopes[file].insert(member.text.to_string(), imported);
                        models[file].references.push(super::model::Reference {
                            span: member.span.clone(),
                            target: DefKey::Item(*key),
                            kind: SymbolKind::TypeAlias,
                        });
                    } else {
                        scopes[file].insert(member.text.to_string(), imported);
                    }
                }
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
        let mut exported = Vec::new();
        for export in modules.selections[prelude]
            .exports
            .iter()
            .filter(|export| export.types)
        {
            let Some(target) = export.target else {
                continue;
            };
            for member in &export.members {
                if let Some(ty) = exports[target].get(member.text.as_str()) {
                    exported.push((
                        member.text.to_string(),
                        ty.clone(),
                        exports[target].aliases.get(member.text.as_str()).copied(),
                    ));
                }
            }
        }
        for scope in &mut scopes {
            for (name, ty, alias) in &exported {
                if !scope.contains_key(name) {
                    if let Some(key) = alias {
                        scope.aliases.insert(name.clone(), *key);
                    }
                    scope.insert(name.clone(), ty.clone());
                }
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

pub(super) fn builder(
    record: &Record,
    scope: &TypeScope,
    model: &mut SemanticModel,
    source: SourceText<'_>,
) -> FunctionInfo {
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
                    "nv::semantic::duplicate_type_parameter",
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
    let arguments = type_parameters
        .iter()
        .enumerate()
        .map(|(index, name)| Type::Parameter {
            function: Arc::new(binder),
            index,
            name: *name,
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
                    model.diagnostics.push(Diagnostic {
                        code: "nv::semantic::duplicate_field",
                        message: format!("field `{}` is already declared", name.text),
                        span: name.span.clone(),
                    });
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
    FunctionInfo {
        public: record.declaration.public,
        type_parameters,
        parameters,
        bindings: HashMap::new(),
        return_type: Some(record.ty.with_nominal_arguments(arguments)),
        owner: None,
        definition: DefKey::Item(record.key),
        body: BodyKey::Item(record.key),
        error_type: None,
        effect_clause: None,
        trait_effect_bound: None,
        bounds: Default::default(),
        role: None,
        contracts: Vec::new(),
    }
}
