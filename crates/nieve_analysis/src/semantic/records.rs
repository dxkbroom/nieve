use std::{
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
};

use super::{
    def_key::{BodyKey, ItemKey, ItemKind},
    model::{Declaration, DefKey, FunctionInfo, Parameter, SemanticModel, SymbolKind},
    module::{Modules, path_name},
    source_text::{Input, SourceText},
    types::Type,
};
use crate::{Diagnostic, ast::Struct};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct TypeScope {
    names: HashMap<String, Type>,
    pub(super) builtin_aliases: HashMap<String, super::builtins::BuiltinTypeInfo>,
}

pub(crate) trait TypeLookup {
    fn type_named(&self, name: &str) -> Option<&Type>;
    fn builtin_alias(&self, name: &str) -> Option<&super::BuiltinTypeInfo>;
}

impl TypeLookup for TypeScope {
    fn type_named(&self, name: &str) -> Option<&Type> {
        self.names.get(name)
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

pub(super) fn collect(
    files: &[Input<'_>],
    modules: &Modules,
    models: &mut [SemanticModel],
) -> (Vec<Record>, Vec<TypeScope>, HashMap<ItemKey, usize>) {
    let mut records = Vec::new();
    let mut positions = HashMap::new();
    let mut scopes = vec![TypeScope::default(); files.len()];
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
            let ty = Type::Struct(key);
            scopes[file].insert(name.text.to_string(), ty.clone());
            let visibility = if declaration.public { "pub " } else { "" };
            let mut signature = format!("{visibility}struct {} {{", name.text);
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
    }
    let mut exports = scopes.clone();
    for (file, (ast, _)) in files.iter().enumerate() {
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
            scopes[file].insert(declaration.name.text.to_string(), ty.clone());
            if declaration.public {
                exports[file].insert(declaration.name.text.to_string(), ty);
            }
        }
    }
    for (file, (ast, _)) in files.iter().enumerate() {
        for import in ast.imports.iter().filter(|import| import.types) {
            let path = path_name(&import.path);
            let Some(target) = modules.resolve(file, &path) else {
                models[file].diagnostics.push(modules.unresolved_import(
                    file,
                    &path,
                    import.module.clone(),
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
                let error = match ty {
                    Some(Type::Struct(key)) if !records[positions[&key]].declaration.public => {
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
                } else if let Some(ty @ Type::Struct(key)) = ty {
                    scopes[file].insert(member.text.to_string(), ty);
                    models[file].references.push(super::model::Reference {
                        span: member.span.clone(),
                        target: DefKey::Item(key),
                        kind: SymbolKind::Struct,
                    });
                } else if let Some(ty) = ty {
                    scopes[file].insert(member.text.to_string(), ty);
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
                if let Type::Struct(key) = ty
                    && target != file
                    && !records[positions[key]].declaration.public
                {
                    continue;
                }
                for (alias, &index) in &modules.aliases[file] {
                    if index == target {
                        scope.insert(format!("{alias}::{name}"), ty.clone());
                    }
                }
                if let Some(path) = &modules.names[target] {
                    scope.insert(format!("{path}::{name}"), ty.clone());
                    for (offset, _) in path.match_indices("::") {
                        let local = &path[offset + 2..];
                        if modules.resolve(file, local) == Some(target) {
                            scope.insert(format!("{local}::{name}"), ty.clone());
                        }
                    }
                }
            }
        }
    }
    (records, scopes, positions)
}

pub(super) fn builder(
    record: &Record,
    scope: &TypeScope,
    model: &mut SemanticModel,
    source: SourceText<'_>,
) -> FunctionInfo {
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
                .and_then(|ty| model.resolve_type(ty, &[], None, scope));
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
        type_parameters: Vec::new(),
        parameters,
        bindings: HashMap::new(),
        return_type: Some(record.ty.clone()),
        owner: None,
        definition: DefKey::Item(record.key),
        body: BodyKey::Item(record.key),
        error_type: None,
    }
}
