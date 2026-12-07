//! Read the declared scope signatures before building the scopes they configure.

use std::{collections::HashMap, ops::Range};

use nieve_base::Name;

use crate::{
    Diagnostic,
    ast::{AnnotationContent, Argument, Expr, InnerAnnotation, ParameterLabel, SourceFile, Text},
};

use super::{core, lang, module::normalize};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Import,
    Export,
    Operations,
}

impl Role {
    fn declared(annotations: &[crate::ast::Annotation]) -> Option<Self> {
        Some(match core::annotation(annotations, lang::ATTRIBUTE)? {
            "scope_import" => Self::Import,
            "scope_export" => Self::Export,
            "scope_operations" => Self::Operations,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selector {
    Types,
    Members,
    Alias,
}

struct Rule {
    role: Role,
    short_name: String,
    selector: Selector,
    label: Name,
}

#[derive(Default)]
pub(super) struct ScopeSchema {
    rules: Vec<Rule>,
    paths: HashMap<Name, Vec<usize>>,
}

/// Arguments of a scope declaration that takes effect before ordinary attribute checking.
pub(super) struct ModuleSelection {
    pub(super) span: Range<usize>,
    pub(super) module: Text,
    pub(super) target: Option<usize>,
    pub(super) members: Vec<Text>,
    pub(super) alias: Option<Text>,
    pub(super) types: bool,
}

#[derive(Default)]
pub(super) struct ScopeSelections {
    pub(super) imports: Vec<ModuleSelection>,
    pub(super) exports: Vec<ModuleSelection>,
    pub(super) activations: Vec<ModuleSelection>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

impl ScopeSchema {
    pub(super) fn new<'a>(
        files: impl IntoIterator<Item = (&'a str, &'a SourceFile)> + Clone,
    ) -> Self {
        let references: HashMap<_, _> = files
            .clone()
            .into_iter()
            .flat_map(|(_, ast)| &ast.types)
            .filter_map(|item| {
                let role = core::annotation(&item.annotations, lang::ATTRIBUTE)?;
                Some((item.name.text, lang::ReferenceKind::parse(role)?))
            })
            .collect();
        let reference_kind = |ty: &crate::ast::TypeName| {
            let (name, []) = ty.named()? else {
                return None;
            };
            let name = normalize(name.text.as_str());
            references.get(name.rsplit("::").next()?).copied()
        };
        let mut schema = Self::default();
        for (module, ast) in files {
            let Some(namespace) = module.strip_prefix("lang::") else {
                continue;
            };
            for declaration in &ast.attributes {
                let Some(role) = Role::declared(&declaration.annotations) else {
                    continue;
                };
                let [module_parameter, selector] = declaration.parameters.as_slice() else {
                    continue;
                };
                if module_parameter.ty.as_ref().and_then(reference_kind)
                    != Some(lang::ReferenceKind::Module)
                {
                    continue;
                }
                let Some((name, arguments)) =
                    selector.ty.as_ref().and_then(crate::ast::TypeName::named)
                else {
                    continue;
                };
                let kind = match (name.text.as_str(), arguments) {
                    ("Vec", [element]) => match reference_kind(element) {
                        Some(lang::ReferenceKind::Type) => Selector::Types,
                        Some(lang::ReferenceKind::Callable) => Selector::Members,
                        _ => continue,
                    },
                    ("String", []) if role == Role::Import => Selector::Alias,
                    _ => continue,
                };
                let label = match &selector.external_label {
                    ParameterLabel::Named(label) => Some(label.text),
                    ParameterLabel::Implicit => {
                        selector.binding.as_ref().map(|binding| binding.text)
                    }
                    ParameterLabel::Positional(_) => None,
                };
                let Some(label) = label else {
                    continue;
                };
                let name = declaration.name.text;
                let short_name = format!("{namespace}::{name}");
                let index = schema.rules.len();
                for path in [
                    &short_name,
                    &format!("nv::{short_name}"),
                    &format!("nv::{module}::{name}"),
                ] {
                    schema.paths.entry(Name::new(path)).or_default().push(index);
                }
                schema.rules.push(Rule {
                    role,
                    short_name,
                    selector: kind,
                    label,
                });
            }
        }
        schema
    }

    pub(super) fn contains(&self, path: &str) -> bool {
        self.paths.contains_key(normalize(path).as_str())
    }

    pub(super) fn member_import(&self) -> Option<(&str, Name)> {
        self.rules
            .iter()
            .find(|rule| rule.role == Role::Import && rule.selector == Selector::Members)
            .map(|rule| (rule.short_name.as_str(), rule.label))
    }

    pub(super) fn decode(&self, ast: &SourceFile) -> ScopeSelections {
        let mut selections = ScopeSelections::default();
        for item in &ast.inner_annotations {
            let Some(rules) = self
                .paths
                .get(normalize(item.annotation.name.text.as_str()).as_str())
            else {
                continue;
            };
            if let Some((role, selection)) = rules.iter().find_map(|&index| {
                let rule = &self.rules[index];
                rule.decode(item).map(|selection| (rule.role, selection))
            }) {
                match role {
                    Role::Import => selections.imports.push(selection),
                    Role::Export => selections.exports.push(selection),
                    Role::Operations => selections.activations.push(selection),
                }
            } else {
                let example = rules
                    .iter()
                    .map(|&index| &self.rules[index])
                    .find(|rule| rule.selector == Selector::Members);
                let message = example.map_or_else(
                    || "expected a module and a selector".to_owned(),
                    |rule| format!("expected `{}: [name]` after the comma", rule.label),
                );
                selections.diagnostics.push(Diagnostic {
                    code: "nv::semantic::annotation",
                    message,
                    span: item.arguments_end..item.arguments_end,
                });
            }
        }
        selections
    }
}

impl Rule {
    fn decode(&self, item: &InnerAnnotation) -> Option<ModuleSelection> {
        let AnnotationContent::Arguments(arguments) = &item.annotation.content else {
            return None;
        };
        let [
            Argument {
                label: None,
                value: Some(Expr::Name(module)),
                ..
            },
            selector,
        ] = arguments.as_slice()
        else {
            return None;
        };
        if selector.label.as_ref()?.text != self.label {
            return None;
        }
        let (members, alias) = match (self.selector, selector.value.as_ref()?) {
            // An unquoted alias is the historical spelling accepted by existing source files.
            (Selector::Alias, Expr::Name(alias)) if identifier(alias.text.as_str()) => {
                (Vec::new(), Some(alias.clone()))
            }
            (Selector::Alias, Expr::String(literal)) => {
                let name = literal.text.strip_prefix('"')?.strip_suffix('"')?;
                if !identifier(name) {
                    return None;
                }
                (
                    Vec::new(),
                    Some(Text {
                        text: Name::new(name),
                        span: literal.span.start + 1..literal.span.end - 1,
                    }),
                )
            }
            (
                Selector::Types | Selector::Members,
                Expr::Collection {
                    items,
                    target: None,
                    entries: false,
                    ..
                },
            ) if !items.is_empty() => {
                let members = items
                    .iter()
                    .map(|item| match &item.value {
                        Expr::Name(member) if identifier(member.text.as_str()) => {
                            Some(member.clone())
                        }
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()?;
                (members, None)
            }
            _ => return None,
        };
        Some(ModuleSelection {
            span: item.span.clone(),
            module: module.clone(),
            target: None,
            members,
            alias,
            types: self.selector == Selector::Types,
        })
    }
}

fn identifier(name: &str) -> bool {
    let mut chars = name.bytes();
    chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == b'_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}
