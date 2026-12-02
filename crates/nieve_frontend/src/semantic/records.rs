use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use super::{
    model::{Declaration, DeclarationId, FunctionInfo, Parameter, SemanticModel, SymbolKind},
    module::PackageLayout,
    types::Type,
};
use crate::{
    Diagnostic,
    ast::{SourceFile, Struct},
};

pub(super) type TypeScope<'a> = HashMap<&'a str, Type<'a>>;

pub(super) struct Record<'ast, 'a> {
    pub file: usize,
    pub declaration: &'ast Struct<'a>,
    pub ty: Type<'a>,
    pub builder: usize,
}

pub(super) fn collect<'ast, 'a>(
    files: &[(&'ast SourceFile<'a>, &'a str)],
    layout: Option<&PackageLayout>,
    models: &mut [SemanticModel<'a>],
) -> (Vec<Record<'ast, 'a>>, Vec<TypeScope<'a>>) {
    let mut records = Vec::new();
    let mut scopes = vec![TypeScope::new(); files.len()];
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
            scopes[file].insert(name.text, ty.clone());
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
            let Some(layout) = layout else {
                models[file].diagnostics.push(Diagnostic {
                    code: "nv::semantic::import_outside_package",
                    message: "module imports require a package".into(),
                    span: import.span.clone(),
                });
                continue;
            };
            let mut path = layout.source_root.clone();
            for part in &import.path {
                path.push(part.text);
            }
            path.set_extension("nv");
            let Some(target) = layout.paths.iter().position(|candidate| *candidate == path) else {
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
                    scopes[file].insert(member.text, ty);
                    models[file].references.push(super::model::Reference {
                        span: member.span.clone(),
                        target: DeclarationId::Struct(index),
                        kind: SymbolKind::Struct,
                    });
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
