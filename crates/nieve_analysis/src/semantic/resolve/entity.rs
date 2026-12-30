//! Bind an annotation argument to a program entity according to its parameter's lang role.

use super::{
    BodyKey, CoreTypes, DefKey, Diagnostic, Expr, Name, Primitive, Reference, Resolver,
    SemanticModel, SymbolKind, Type, expression_span, normalize,
};
use crate::Code;
use crate::semantic::{
    constant::ConstValue,
    lang::ReferenceKind,
    lints::{DOMAIN_MODULES, declaration},
};

pub(super) fn expects_reference(ty: &Type) -> bool {
    match ty {
        Type::EntityRef(..) => true,
        Type::Applied(Primitive::Vec, arguments) => {
            arguments.first().is_some_and(expects_reference)
        }
        _ => false,
    }
}

pub(super) fn read(
    model: &SemanticModel,
    resolver: &dyn Resolver,
    expression: &Expr,
    expected: &Type,
    within: Option<crate::FileId>,
    references: &mut Vec<Reference>,
) -> Result<ConstValue, Diagnostic> {
    if let Type::Applied(Primitive::Vec, arguments) = expected
        && let [element] = arguments.as_ref()
    {
        let Expr::Collection {
            items,
            target: None,
            entries: false,
            ..
        } = expression
        else {
            return Err(invalid(
                expression,
                format!("expected a list of `{element}` names"),
            ));
        };
        return items
            .iter()
            .map(|item| read(model, resolver, &item.value, element, within, references))
            .collect::<Result<Vec<_>, _>>()
            .map(ConstValue::List);
    }
    let Type::EntityRef(kind, _) = expected else {
        unreachable!("only reference-typed parameters are handled here");
    };
    let Expr::Name(name) = expression else {
        return Err(invalid(
            expression,
            format!("expected a name for `{expected}`"),
        ));
    };
    let path = normalize(name.text.as_str());
    let path = if let Some(module) = within {
        let Some(qualifier) = resolver
            .reference_module_name(module)
            .filter(|_| !path.contains("::"))
        else {
            return Err(invalid(
                expression,
                "expected an unqualified name from the selected module".into(),
            ));
        };
        format!("{qualifier}::{path}")
    } else {
        path
    };
    let name_key = Name::new(&path);
    let member = path.rsplit("::").next().unwrap_or(&path);
    let member_span = name.span.end - member.len()..name.span.end;
    let mut reference = |target, kind| {
        references.push(Reference {
            span: member_span.clone(),
            target,
            kind,
        })
    };
    let value = match kind {
        ReferenceKind::Module => resolver.module_reference(name_key).map(ConstValue::Module),
        ReferenceKind::Type => type_completion_target(
            &model.core,
            resolver,
            path.strip_prefix("self::").unwrap_or(&path),
        )
        .map(|(key, kind)| {
            reference(key, kind);
            ConstValue::Type(key)
        }),
        ReferenceKind::Callable => callable_targets(resolver, name_key).map(|keys| {
            if let [key] = keys.as_slice() {
                let kind = match key {
                    DefKey::Item(item) if item.kind == super::ItemKind::Operation => {
                        SymbolKind::Operation
                    }
                    DefKey::Item(item) if item.kind == super::ItemKind::Attribute => {
                        SymbolKind::Attribute
                    }
                    _ => SymbolKind::Function,
                };
                reference(*key, kind);
            }
            ConstValue::Callables(keys)
        }),
        ReferenceKind::Parameter => resolver.parameter_reference(name_key).map(|key| {
            reference(key, SymbolKind::Parameter);
            ConstValue::Parameter(key)
        }),
        ReferenceKind::Lint | ReferenceKind::Diagnostic => match Code::parse(&path) {
            Some(code) if *kind == ReferenceKind::Lint && !code.level().is_lint() => {
                return Err(Code::AnnotationNotALint.diagnostic(
                    format!("`{path}` is an error; lint attributes cannot change its level"),
                    expression_span(expression),
                ));
            }
            code => code.map(|code| {
                let domain = Name::new(&format!("{DOMAIN_MODULES}::{}", code.domain()));
                if let Some(module) = resolver.module_reference(domain) {
                    reference(declaration(module, code), SymbolKind::Diagnostic);
                }
                ConstValue::Diagnostic(code)
            }),
        },
        ReferenceKind::Requirement => resolver.requirement_reference(name_key).map(|key| {
            reference(key, SymbolKind::Requirement);
            ConstValue::Requirement(key)
        }),
    };
    value.ok_or_else(|| invalid(expression, format!("unknown `{expected}` name `{path}`")))
}

fn type_completion_target(
    core: &CoreTypes,
    resolver: &dyn Resolver,
    path: &str,
) -> Option<(DefKey, SymbolKind)> {
    if let Some(key) = resolver.type_alias(path) {
        return Some((DefKey::Item(key), SymbolKind::TypeAlias));
    }
    match resolver.type_named(path) {
        Some(Type::Struct(ty)) => Some((DefKey::Item(ty.key), SymbolKind::Struct)),
        Some(Type::Enum(ty)) => Some((DefKey::Item(ty.key), SymbolKind::Enum)),
        Some(Type::Trait(ty)) => Some((DefKey::Item(ty.key), SymbolKind::Trait)),
        Some(_) => None,
        None => {
            let info = resolver.builtin_alias(path).or_else(|| core.info(path))?;
            Some((
                DefKey::BuiltinType {
                    module: info.module,
                    declaration: info.declaration,
                },
                SymbolKind::BuiltinType,
            ))
        }
    }
}

fn callable_targets(resolver: &dyn Resolver, name: Name) -> Option<Vec<DefKey>> {
    if let Some(operation) = resolver.operation(name.as_str()) {
        return Some(vec![operation.operation]);
    }
    let names = if let Some((module, member)) = name.as_str().rsplit_once("::") {
        resolver.qualified(module, member)
    } else {
        resolver
            .name(name)
            .or_else(|| resolver.family(name))
            .map(std::borrow::Cow::into_owned)
    };
    let mut keys: Vec<_> = names
        .into_iter()
        .flatten()
        .filter_map(|key| match key {
            BodyKey::Function(key) => Some(DefKey::Function(key)),
            BodyKey::Item(key) => Some(DefKey::Item(key)),
            BodyKey::File(_) => None,
        })
        .collect();
    if keys.is_empty() {
        keys.extend(
            resolver
                .attribute_family(name)
                .iter()
                .map(|attribute| DefKey::Item(attribute.key)),
        );
    }
    (!keys.is_empty()).then_some(keys)
}

fn invalid(expression: &Expr, message: String) -> Diagnostic {
    Code::AnnotationInvalidReference.diagnostic(message, expression_span(expression))
}

impl super::PackageScope {
    pub(crate) fn reference_completions(
        &self,
        model: &SemanticModel,
        file: usize,
        expected: &Type,
        within: Option<&str>,
    ) -> Vec<(String, SymbolKind)> {
        let core = &model.core;
        let expected = match expected {
            Type::Applied(Primitive::Vec, items) => match items.as_ref() {
                [element] => element,
                _ => return Vec::new(),
            },
            expected => expected,
        };
        if let Type::Enum(ty) = expected {
            return self
                .enum_positions
                .get(&ty.key)
                .into_iter()
                .flat_map(|&index| &self.enumerations[index].declaration.variants)
                .filter_map(|variant| variant.name.as_ref())
                .map(|name| (format!(".{}", name.text), SymbolKind::Reference))
                .collect();
        }
        let Type::EntityRef(kind, _) = expected else {
            return Vec::new();
        };
        let owner = within.and_then(|path| self.modules.resolve(file, path));
        if within.is_some() && owner.is_none() {
            return Vec::new();
        }
        match kind {
            ReferenceKind::Module => self
                .modules
                .module_spellings(file)
                .into_iter()
                .map(|name| (name.to_owned(), SymbolKind::Module))
                .collect(),
            ReferenceKind::Type => {
                let scope = self.scope(file, None);
                let mut names: Vec<_> = self.types[file]
                    .keys()
                    .map(String::as_str)
                    .chain(self.types[file].builtin_aliases.keys().map(String::as_str))
                    .chain(core.type_names())
                    .collect();
                names.sort_unstable();
                names.dedup();
                names
                    .into_iter()
                    .filter_map(|path| {
                        let (_, kind) = type_completion_target(core, &scope, path)?;
                        let name = match owner {
                            Some(owner) if owner == file => match path.rsplit_once("::") {
                                Some((module, name))
                                    if self.modules.resolve(file, module) == Some(owner) =>
                                {
                                    name
                                }
                                None if self.types[file].contains_key(path) => path,
                                _ => return None,
                            },
                            Some(owner) => {
                                let (module, name) = path.rsplit_once("::")?;
                                (self.modules.names[owner].as_deref() == Some(module))
                                    .then_some(name)?
                            }
                            None => path,
                        };
                        Some((name.to_owned(), kind))
                    })
                    .collect()
            }
            ReferenceKind::Callable => {
                let owner = owner.unwrap_or(file);
                let mut names: Vec<_> = self.families[owner]
                    .iter()
                    .filter(|(_, indices)| {
                        indices.iter().any(|&index| {
                            (within.is_none() || self.function_files[index] == owner)
                                && (file == owner || self.functions[index].public)
                        })
                    })
                    .map(|(name, _)| (name.to_string(), SymbolKind::Function))
                    .collect();
                names.extend(
                    self.operations
                        .reference_names(file, owner)
                        .map(|name| (name.to_string(), SymbolKind::Operation)),
                );
                names.extend(
                    self.attributes[owner]
                        .iter()
                        .filter_map(|(name, definitions)| {
                            if name.as_str().contains("::") {
                                return None;
                            }
                            definitions
                                .iter()
                                .any(|attribute| {
                                    (within.is_none() || attribute.key.file.index() == owner)
                                        && (file == owner || attribute.callable.public)
                                })
                                .then(|| (name.to_string(), SymbolKind::Attribute))
                        }),
                );
                names
            }
            ReferenceKind::Parameter => Vec::new(),
            ReferenceKind::Lint | ReferenceKind::Diagnostic => Code::ALL
                .iter()
                .filter(|code| *kind == ReferenceKind::Diagnostic || code.level().is_lint())
                .map(|code| (code.as_str().to_owned(), SymbolKind::Diagnostic))
                .collect(),
            ReferenceKind::Requirement => {
                let owner = owner.unwrap_or(file);
                self.requirements
                    .names_in(owner)
                    .filter(|(_, info)| file == owner || info.public)
                    .map(|(name, _)| (name.to_string(), SymbolKind::Requirement))
                    .collect()
            }
        }
    }
}
