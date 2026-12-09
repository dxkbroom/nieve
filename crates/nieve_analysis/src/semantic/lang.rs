use std::collections::{HashMap, hash_map::Entry};

use crate::ast::{Annotation, AnnotationContent};

use super::{
    SemanticModel, Type, def_key::ItemKind, module::Modules, records::TypeScope, source_text::Input,
};

pub(super) const ATTRIBUTE: &str = "compiler::lang";
pub(super) const DOCUMENTATION_LITERAL_ROLE: &str = "documentation_literal";

pub(super) fn is_prelude(ast: &crate::ast::SourceFile) -> bool {
    ast.inner_annotations.iter().any(|item| {
        super::core::annotation(std::slice::from_ref(&item.annotation), ATTRIBUTE)
            == Some("prelude")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ReferenceKind {
    Module,
    Type,
    Callable,
    Parameter,
    Lint,
}

impl ReferenceKind {
    pub(super) fn role(self) -> &'static str {
        match self {
            Self::Module => "module_ref",
            Self::Type => "type_ref",
            Self::Callable => "callable_ref",
            Self::Parameter => "param_ref",
            Self::Lint => "lint_ref",
        }
    }

    pub(super) fn parse(role: &str) -> Option<Self> {
        [
            Self::Module,
            Self::Type,
            Self::Callable,
            Self::Parameter,
            Self::Lint,
        ]
        .into_iter()
        .find(|kind| kind.role() == role)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LangItem {
    Result,
    Report,
    Iterator,
    Iterable,
    Option,
    Collection,
    FromElements,
    FromEntries,
    Equatable,
    Hashable,
    Entry,
    NonSuspending,
    Infallible,
    ContractCallCount,
    ContractOutcome,
    ContractTypeTest,
    ProjectName,
    TextLiteral,
    IntegerLiteral,
    NumberLiteral,
    Resource,
    CodeObject,
    ReflectedField,
    ReflectedVariant,
    FieldRef,
    Reference(ReferenceKind),
}

impl LangItem {
    pub(super) const LITERAL_INPUTS: [Self; 3] =
        [Self::TextLiteral, Self::IntegerLiteral, Self::NumberLiteral];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Result => "result",
            Self::Report => "report",
            Self::Iterator => "iterator",
            Self::Iterable => "iterable",
            Self::Option => "option",
            Self::Collection => "collection",
            Self::FromElements => "from_elements",
            Self::FromEntries => "from_entries",
            Self::Equatable => "equatable",
            Self::Hashable => "hashable",
            Self::Entry => "entry",
            Self::NonSuspending => "non_suspending",
            Self::Infallible => "infallible",
            Self::ContractCallCount => "contract_call_count",
            Self::ContractOutcome => "contract_outcome",
            Self::ContractTypeTest => "contract_type_test",
            Self::ProjectName => "project_name",
            Self::TextLiteral => "text_literal",
            Self::IntegerLiteral => "integer_literal",
            Self::NumberLiteral => "number_literal",
            Self::Resource => "resource",
            Self::CodeObject => "code_object",
            Self::ReflectedField => "reflected_field",
            Self::ReflectedVariant => "reflected_variant",
            Self::FieldRef => "field_ref",
            Self::Reference(kind) => kind.role(),
        }
    }

    pub(super) fn is_opaque(name: &str) -> bool {
        matches!(
            Self::parse(name),
            Some(
                Self::ContractTypeTest
                    | Self::ProjectName
                    | Self::TextLiteral
                    | Self::IntegerLiteral
                    | Self::NumberLiteral
                    | Self::Resource
                    | Self::CodeObject
                    | Self::FieldRef
            )
        )
    }

    fn parse(name: &str) -> Option<Self> {
        [
            Self::Result,
            Self::Report,
            Self::Iterator,
            Self::Iterable,
            Self::Option,
            Self::Collection,
            Self::FromElements,
            Self::FromEntries,
            Self::Equatable,
            Self::Hashable,
            Self::Entry,
            Self::NonSuspending,
            Self::Infallible,
            Self::ContractCallCount,
            Self::ContractOutcome,
            Self::ContractTypeTest,
            Self::ProjectName,
            Self::TextLiteral,
            Self::IntegerLiteral,
            Self::NumberLiteral,
            Self::Resource,
            Self::CodeObject,
            Self::ReflectedField,
            Self::ReflectedVariant,
            Self::FieldRef,
        ]
        .into_iter()
        .find(|role| role.name() == name)
        .or_else(|| ReferenceKind::parse(name).map(Self::Reference))
    }

    fn accepts(self, ty: &Type, file: usize) -> bool {
        let (key, arity) = match (self, ty) {
            (
                Self::Result
                | Self::Report
                | Self::Option
                | Self::ContractCallCount
                | Self::ContractOutcome,
                Type::Enum(ty),
            ) => (ty.key, ty.arity),
            (
                Self::Iterator
                | Self::Iterable
                | Self::Collection
                | Self::FromElements
                | Self::FromEntries
                | Self::Equatable
                | Self::Hashable
                | Self::NonSuspending
                | Self::Infallible,
                Type::Trait(ty),
            ) => (ty.key, ty.arity),
            (Self::Entry | Self::ReflectedField | Self::ReflectedVariant, Type::Struct(ty)) => {
                (ty.key, ty.arity)
            }
            (
                Self::ContractTypeTest
                | Self::ProjectName
                | Self::TextLiteral
                | Self::IntegerLiteral
                | Self::NumberLiteral
                | Self::Resource
                | Self::CodeObject
                | Self::FieldRef,
                Type::Opaque(shape),
            ) => (shape.key, shape.arity),
            (Self::Reference(kind), Type::EntityRef(actual, key)) if kind == *actual => (*key, 0),
            _ => return false,
        };
        let expected_arity = match self {
            Self::Result | Self::Entry => 2,
            Self::FromElements
            | Self::FromEntries
            | Self::Equatable
            | Self::Hashable
            | Self::NonSuspending
            | Self::Infallible
            | Self::ContractCallCount
            | Self::ContractOutcome
            | Self::ContractTypeTest
            | Self::ProjectName
            | Self::TextLiteral
            | Self::IntegerLiteral
            | Self::NumberLiteral
            | Self::Resource
            | Self::CodeObject
            | Self::ReflectedField
            | Self::ReflectedVariant
            | Self::FieldRef
            | Self::Reference(_) => 0,
            _ => 1,
        };
        key.file.index() == file && arity == expected_arity
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OperationRole {
    Equals,
    LessThan,
}

impl OperationRole {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::LessThan => "less_than",
        }
    }

    pub(super) fn parse(name: &str) -> Option<Self> {
        [Self::Equals, Self::LessThan]
            .into_iter()
            .find(|role| role.name() == name)
    }
}

/// Callable roles used by semantic analysis independently of the execution hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CallableRole {
    NumericLiteral,
    DefaultTextLiteral,
    DocumentationLiteral,
    Try,
    TryReport,
    Is,
    Throw,
    ResultOrThrow,
    OptionMap,
    ResultMap,
    ResultMapErr,
    IteratorNext,
    MemberwiseInitializer,
}

impl CallableRole {
    pub(super) fn resolve(annotations: &[Annotation], model: &mut SemanticModel) -> Option<Self> {
        let name = super::core::annotation(annotations, ATTRIBUTE)?;
        let role = match name {
            "try" => Self::Try,
            "try_report" => Self::TryReport,
            "is" => Self::Is,
            "throw" => Self::Throw,
            "result_or_throw" => Self::ResultOrThrow,
            "option_map" => Self::OptionMap,
            "result_map" => Self::ResultMap,
            "result_map_err" => Self::ResultMapErr,
            "iterator_next" => Self::IteratorNext,
            "memberwise_initializer" => Self::MemberwiseInitializer,
            "numeric_literal" => Self::NumericLiteral,
            "default_text_literal" => Self::DefaultTextLiteral,
            DOCUMENTATION_LITERAL_ROLE => Self::DocumentationLiteral,
            _ => {
                let annotation = annotations
                    .iter()
                    .find(|item| item.name.text == ATTRIBUTE)?;
                model.report(
                    "nv::semantic::lang_item",
                    format!("unknown callable role `{name}`"),
                    annotation.name.span.clone(),
                );
                return None;
            }
        };
        Some(role)
    }
}

pub(super) fn collect(
    files: &[Input<'_>],
    modules: &Modules,
    types: &[TypeScope],
    models: &mut [SemanticModel],
) -> HashMap<LangItem, Type> {
    let mut roles = HashMap::new();
    for file in modules.bundled_first() {
        let (ast, _) = files[file];
        let trusted = modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems);
        let declarations = ast
            .enums
            .iter()
            .map(|item| {
                (
                    item.name.as_ref(),
                    ItemKind::Enum,
                    item.annotations.as_slice(),
                )
            })
            .chain(ast.structs.iter().map(|item| {
                (
                    item.name.as_ref(),
                    ItemKind::Struct,
                    item.annotations.as_slice(),
                )
            }))
            .chain(ast.traits.iter().map(|item| {
                (
                    Some(&item.name),
                    ItemKind::Trait,
                    item.annotations.as_slice(),
                )
            }))
            .chain(
                ast.types
                    .iter()
                    .filter(|item| {
                        super::core::annotation(&item.annotations, ATTRIBUTE).is_some_and(|role| {
                            ReferenceKind::parse(role).is_some() || LangItem::is_opaque(role)
                        })
                    })
                    .map(|item| {
                        (
                            Some(&item.name),
                            ItemKind::Type,
                            item.annotations.as_slice(),
                        )
                    }),
            );
        for (name, kind, annotations) in declarations {
            let model = &mut models[file];
            for annotation in annotations
                .iter()
                .filter(|item| item.name.text == ATTRIBUTE)
            {
                if !trusted {
                    model.report(
                        "nv::semantic::lang_item",
                        "this package lacks the trusted LangItems permission".into(),
                        annotation.name.span.clone(),
                    );
                } else if let Some(role) = role(annotation, model)
                    && let Some(name) = name
                {
                    let ty = types[file].get(name.text.as_str()).filter(|ty| {
                        matches!(
                            (kind, *ty),
                            (ItemKind::Enum, Type::Enum(_))
                                | (ItemKind::Trait, Type::Trait(_))
                                | (ItemKind::Struct, Type::Struct(_))
                                | (ItemKind::Type, Type::EntityRef(..) | Type::Opaque(_))
                        ) && role.accepts(ty, file)
                    });
                    insert(&mut roles, role, annotation, ty, model);
                }
            }
        }
    }
    roles
}

fn role(annotation: &Annotation, model: &mut SemanticModel) -> Option<LangItem> {
    let AnnotationContent::String(value) = &annotation.content else {
        model.report(
            "nv::semantic::lang_item",
            "a lang item role must be a string literal".into(),
            annotation.name.span.clone(),
        );
        return None;
    };
    let spelling = value.text.trim_matches('"');
    let role = LangItem::parse(spelling);
    if role.is_none() {
        model.report(
            "nv::semantic::lang_item",
            format!("unknown lang item `{spelling}`"),
            value.span.clone(),
        );
    }
    role
}

fn insert(
    roles: &mut HashMap<LangItem, Type>,
    role: LangItem,
    annotation: &Annotation,
    ty: Option<&Type>,
    model: &mut SemanticModel,
) {
    let message = match (ty, roles.entry(role)) {
        (Some(ty), Entry::Vacant(entry)) => {
            entry.insert(ty.clone());
            return;
        }
        (Some(_), Entry::Occupied(_)) => "lang item role is already declared",
        (None, _) => "lang item role requires a declaration of the matching kind and arity",
    };
    model.report(
        "nv::semantic::lang_item",
        message.into(),
        annotation.name.span.clone(),
    );
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    const LOOP: &str = indoc! {r#"
        function sum() -> Int {
            var sum = 0;
            for item in [1, 2] {
                sum = add(sum, item);
            }
            sum
        }
    "#};

    #[test]
    fn a_for_loop_uses_the_role_after_a_bundled_trait_is_renamed() {
        let mut analyzed = Analyzed::source(LOOP);
        assert!(analyzed.diagnostics().is_empty());
        analyzed.edit_bundled(|source| source.replace("Iterable", "Traversable"));
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
    }

    #[test]
    fn a_missing_role_is_reported_at_its_use() {
        let mut analyzed = Analyzed::source(LOOP);
        analyzed.edit_bundled(|source| source.replace(r#"#[compiler::lang("iterable")]"#, ""));
        let diagnostics = analyzed.diagnostics();
        let missing = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "nv::semantic::lang_item")
            .unwrap();
        assert_eq!(missing.message, "missing bundled lang item `iterable`");
        assert_eq!(&LOOP[missing.span.clone()], "[1, 2]");
    }
}
