use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
};

use super::{
    model::{Declaration, DeclarationId, FunctionInfo, Parameter, SemanticModel, SymbolKind},
    module::{Modules, path_name},
    types::Type,
};
use crate::{
    Diagnostic,
    ast::{SourceFile, Struct},
};

#[derive(Clone, Default)]
pub(super) struct TypeScope<'a> {
    names: HashMap<String, Type<'a>>,
    pub(super) builtin_aliases: HashMap<String, &'static super::builtins::BuiltinTypeInfo>,
}

impl<'a> Deref for TypeScope<'a> {
    type Target = HashMap<String, Type<'a>>;
    fn deref(&self) -> &Self::Target {
        &self.names
    }
}
impl DerefMut for TypeScope<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.names
    }
}

pub(super) struct Record<'ast, 'a> {
    pub file: usize,
    pub declaration: &'ast Struct<'a>,
    pub ty: Type<'a>,
    pub builder: usize,
}

pub(super) fn collect<'ast, 'a>(
    files: &[(&'ast SourceFile<'a>, &'a str)],
    modules: &Modules,
    models: &mut [SemanticModel<'a>],
) -> (Vec<Record<'ast, 'a>>, Vec<TypeScope<'a>>) {
    let mut records = Vec::new();
    let mut scopes = vec![TypeScope::default(); files.len()];
    for (file, (ast, source)) in files.iter().enumerate() {
        for declaration in &ast.structs {
            let Some(name) = &declaration.name else {
                continue;
            };
            if scopes[file].contains_key(name.text) || super::builtins::is_builtin_type(name.text) {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::duplicate_type",
                    message: format!("type `{}` is already declared", name.text),
                    span: name.span.clone(),
                });
                continue;
            }
            let index = records.len();
            let ty = Type::Struct {
                index,
                name: name.text,
            };
            scopes[file].insert(name.text.to_owned(), ty.clone());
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
                id: DeclarationId::Struct(index),
                span: name.span.clone(),
                signature: signature.into(),
                kind: SymbolKind::Struct,
            });
            records.push(Record {
                file,
                declaration,
                ty,
                builder: 0,
            });
        }
    }
    let exports = scopes.clone();
    for (file, (ast, _)) in files.iter().enumerate() {
        for import in ast.imports.iter().filter(|import| import.types) {
            if modules.names[file].is_none()
                && modules.resolve(file, &path_name(&import.path)).is_none()
            {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::import_outside_package",
                    message: "module imports require a package".into(),
                    span: import.span.clone(),
                });
                continue;
            }
            let Some(target) = modules.resolve(file, &path_name(&import.path)) else {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::unknown_module",
                    message: format!(
                        "unknown module `{}`",
                        import
                            .path
                            .iter()
                            .map(|part| part.text)
                            .collect::<Vec<_>>()
                            .join("::")
                    ),
                    span: import.module.clone(),
                });
                continue;
            };
            for member in &import.members {
                let ty = exports[target].get(member.text).cloned();
                let error = match ty {
                    Some(Type::Struct { index, .. }) if !records[index].declaration.public => {
                        Some(("nv::semantic::private_member", "is private"))
                    }
                    Some(_)
                        if scopes[file].contains_key(member.text)
                            || super::builtins::is_builtin_type(member.text) =>
                    {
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
                } else if let Some(ty @ Type::Struct { index, .. }) = ty {
                    scopes[file].insert(member.text.to_owned(), ty);
                    models[file].references.push(super::model::Reference {
                        span: member.span.clone(),
                        target: DeclarationId::Struct(index),
                        kind: SymbolKind::Struct,
                    });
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
                    if let Some(info) =
                        super::builtins::builtin_type_info(&format!("{name}::{local}"))
                    {
                        scope
                            .builtin_aliases
                            .insert(format!("{alias}::{local}"), info);
                    }
                }
            }
        }
        for (target, types) in exports.iter().enumerate() {
            if !modules.can_access(file, target) {
                continue;
            }
            for (name, ty) in types.iter() {
                let Type::Struct { index, .. } = ty else {
                    continue;
                };
                if target != file && !records[*index].declaration.public {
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
    (records, scopes)
}

pub(super) fn builder<'a>(
    owner: usize,
    record: &Record<'_, 'a>,
    id: usize,
    scope: &TypeScope<'a>,
    model: &mut SemanticModel<'a>,
    source: &'a str,
) -> FunctionInfo<'a> {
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
                .and_then(|ty| model.resolve_type(ty, id, &[], scope));
            let field_id = DeclarationId::Field { owner, field };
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
                    .unwrap_or_default(),
                signature_suffix: item
                    .ty
                    .as_ref()
                    .and_then(|ty| source.get(ty.span.end..item.span.end))
                    .unwrap_or_default(),
                has_default: item.default.is_some(),
                default_type: RefCell::new(None),
            }
        })
        .collect();
    FunctionInfo {
        id,
        public: record.declaration.public,
        type_parameters: Vec::new(),
        parameters,
        bindings: HashMap::new(),
        return_type: Some(record.ty.clone()),
        owner: None,
        definition: DeclarationId::Struct(owner),
        error_type: None,
    }
}
