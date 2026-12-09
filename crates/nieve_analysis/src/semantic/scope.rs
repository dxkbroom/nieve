//! Read the declared scope signatures before building the scopes they configure.

use std::{collections::HashMap, ops::Range};

use nieve_base::{FileId, Name};

use crate::{
    Diagnostic,
    ast::{AnnotationContent, Argument, Expr, InnerAnnotation, ParameterLabel, SourceFile, Text},
};

use super::{
    constant::ConstValue,
    core,
    def_key::{DefKey, ItemKey, ItemKind},
    lang,
    model::{Reference, SemanticModel, SymbolKind},
    module::normalize,
    types::Type,
};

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
    key: ItemKey,
    role: Role,
    short_name: String,
    selector: Selector,
    module_type: Type,
    fields: [Name; 2],
    label: Name,
}

#[derive(Default)]
pub(super) struct ScopeSchema {
    rules: Vec<Rule>,
    paths: HashMap<Name, Vec<usize>>,
}

/// Arguments of a scope declaration that takes effect before ordinary attribute checking.
pub(super) struct ModuleSelection {
    attribute: ItemKey,
    annotation_span: Range<usize>,
    fields: [Name; 2],
    pub(super) span: Range<usize>,
    pub(super) module: Text,
    pub(super) loader: Option<Expr>,
    pub(super) target: Option<usize>,
    pub(super) members: Vec<Text>,
    pub(super) alias: Option<Text>,
    pub(super) types: bool,
}

impl ModuleSelection {
    /// Keep the bootstrap result in the same table as ordinary checked attribute arguments.
    pub(super) fn store(&self, file: usize, model: &mut SemanticModel, value: ConstValue) {
        let Some(module) = self.target else { return };
        let module = if self.loader.is_some() {
            ConstValue::CodeObject(self.module.text.to_string())
        } else {
            ConstValue::Module(FileId::new(module))
        };
        model.attribute_values.push((
            DefKey::Module(FileId::new(file)),
            super::model::AttributeValue {
                attribute: self.attribute,
                span: self.annotation_span.clone(),
                retention: Default::default(),
                value_type: None,
                value: ConstValue::Record {
                    owner: self.attribute,
                    fields: self.fields.into_iter().zip([module, value]).collect(),
                },
            },
        ));
        model.references.push(Reference {
            span: self.annotation_span.clone(),
            target: DefKey::Item(self.attribute),
            kind: SymbolKind::Attribute,
        });
    }
}

#[derive(Default)]
pub(super) struct ScopeSelections {
    pub(super) imports: Vec<ModuleSelection>,
    pub(super) exports: Vec<ModuleSelection>,
    pub(super) activations: Vec<ModuleSelection>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

pub(crate) struct LoadedImport {
    pub(crate) module: Result<String, Diagnostic>,
    pub(crate) call: SemanticModel,
}

pub(crate) type LoadedImports = HashMap<(usize, usize), LoadedImport>;

impl ScopeSchema {
    pub(super) fn new<'a>(
        files: impl IntoIterator<Item = (usize, &'a str, &'a SourceFile)> + Clone,
    ) -> Self {
        let references: HashMap<_, _> = files
            .clone()
            .into_iter()
            .flat_map(|(file, _, ast)| ast.types.iter().map(move |item| (file, item)))
            .filter_map(|(file, item)| {
                let role = core::annotation(&item.annotations, lang::ATTRIBUTE)?;
                let key = ItemKey::new(file, ItemKind::Type, item.name.text, 0);
                let ty = if role == lang::LangItem::CodeObject.name() {
                    Type::opaque(key, 0)
                } else {
                    Type::EntityRef(lang::ReferenceKind::parse(role)?, key)
                };
                Some((item.name.text, ty))
            })
            .collect();
        let reference_type = |ty: &crate::ast::TypeName| {
            let (name, []) = ty.named()? else {
                return None;
            };
            let name = normalize(name.text.as_str());
            references.get(name.rsplit("::").next()?).cloned()
        };
        let mut schema = Self::default();
        for (file, module, ast) in files {
            let Some(namespace) = module.strip_prefix("lang::") else {
                continue;
            };
            let mut ordinals = HashMap::<Name, usize>::new();
            for declaration in &ast.attributes {
                let ordinal = ordinals.entry(declaration.name.text).or_default();
                let key = ItemKey::new(file, ItemKind::Attribute, declaration.name.text, *ordinal);
                *ordinal += 1;
                let Some(role) = Role::declared(&declaration.annotations) else {
                    continue;
                };
                let [module_parameter, selector] = declaration.parameters.as_slice() else {
                    continue;
                };
                let Some(module_type) = module_parameter.ty.as_ref().and_then(reference_type)
                else {
                    continue;
                };
                if !matches!(module_type, Type::EntityRef(lang::ReferenceKind::Module, _))
                    && !(role == Role::Import && matches!(module_type, Type::Opaque(_)))
                {
                    continue;
                }
                let Some((name, arguments)) =
                    selector.ty.as_ref().and_then(crate::ast::TypeName::named)
                else {
                    continue;
                };
                let kind = match (name.text.as_str(), arguments) {
                    ("Vec", [element]) => {
                        let Some(Type::EntityRef(kind, _)) = reference_type(element) else {
                            continue;
                        };
                        match kind {
                            lang::ReferenceKind::Type => Selector::Types,
                            lang::ReferenceKind::Callable => Selector::Members,
                            _ => continue,
                        }
                    }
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
                let (Some(module_binding), Some(selector_binding)) =
                    (&module_parameter.binding, &selector.binding)
                else {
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
                    key,
                    role,
                    short_name,
                    selector: kind,
                    module_type,
                    fields: [module_binding.text, selector_binding.text],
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
                value: Some(source),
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
        let (module, loader) = match (&self.module_type, source) {
            (Type::EntityRef(lang::ReferenceKind::Module, _), Expr::Name(module)) => {
                (module.clone(), None)
            }
            (Type::Opaque(_), Expr::Call { span, .. }) => (
                Text {
                    text: Name::new(""),
                    span: span.clone(),
                },
                Some(source.clone()),
            ),
            _ => return None,
        };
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
            attribute: self.key,
            annotation_span: item.annotation.name.span.clone(),
            fields: self.fields,
            span: item.span.clone(),
            module,
            loader,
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
