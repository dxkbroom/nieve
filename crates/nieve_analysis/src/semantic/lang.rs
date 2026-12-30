use std::collections::{HashMap, hash_map::Entry};

use crate::ast::{Annotation, AnnotationContent};

use super::{
    SemanticModel, Type, def_key::ItemKind, module::Modules, records::TypeScope, source_text::Input,
};
use crate::Code;

pub(super) const ATTRIBUTE: &str = "compiler::lang";

macro_rules! roles {
    ($($variant:ident => $name:literal,)*) => {
        /// Every role a `compiler::lang("role")` annotation can name. The role string is resolved
        /// into this closed enum once, where the annotation is read, so use sites match variants.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum Role {
            $($variant,)*
        }

        impl Role {
            pub(crate) fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            pub(crate) fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

roles! {
    AttributeRetention => "attribute_retention",
    AttributeTargets => "attribute_targets",
    BoolFalse => "bool_false",
    BoolTrue => "bool_true",
    BytesLiteral => "bytes_literal",
    CallableRef => "callable_ref",
    CharLiteral => "char_literal",
    Cause => "cause",
    CodeObject => "code_object",
    Collection => "collection",
    ComptimeFunction => "comptime_function",
    ContractAtLeastOnce => "contract_at_least_once",
    ContractAtMostOnce => "contract_at_most_once",
    ContractCallCount => "contract_call_count",
    ContractCallsInPlace => "contract_calls_in_place",
    ContractExactlyOnce => "contract_exactly_once",
    ContractImplies => "contract_implies",
    ContractOutcome => "contract_outcome",
    ContractReturned => "contract_returned",
    ContractReturnedNormally => "contract_returned_normally",
    ContractTypeTest => "contract_type_test",
    ContractUnknownCount => "contract_unknown_count",
    Convert => "convert",
    DefaultBytesLiteral => "default_bytes_literal",
    DefaultCharLiteral => "default_char_literal",
    DefaultElements => "default_elements",
    DefaultEntries => "default_entries",
    DefaultFractional => "default_fractional",
    DefaultInteger => "default_integer",
    DefaultStorage => "default_storage",
    DefaultTextLiteral => "default_text_literal",
    DeriveTemplate => "derive_template",
    DiagnosticExpect => "diagnostic_expect",
    DiagnosticRef => "diagnostic_ref",
    DiagnosticLevel => "diagnostic_level",
    Documentation => "documentation",
    DocumentationLiteral => "documentation_literal",
    Entry => "entry",
    Equals => "equals",
    Equatable => "equatable",
    ErrorsOf => "errors_of",
    Exit => "exit",
    FieldRef => "field_ref",
    FromElements => "from_elements",
    FromEntries => "from_entries",
    Hashable => "hashable",
    Display => "display",
    InterpolationBuilder => "interpolation_builder",
    FromInterpolation => "from_interpolation",
    InterpolationSegments => "interpolation_segments",
    Debug => "debug",
    Infallible => "infallible",
    IntegerLiteral => "integer_literal",
    Iterable => "iterable",
    Iterator => "iterator",
    IteratorNext => "iterator_next",
    LessThan => "less_than",
    LintAllow => "lint_allow",
    LintDeny => "lint_deny",
    LintRef => "lint_ref",
    LintWarn => "lint_warn",
    MemberwiseInitializer => "memberwise_initializer",
    ModuleRef => "module_ref",
    MostSpecificOverload => "most_specific_overload",
    Narrow => "narrow",
    NonSuspending => "non_suspending",
    NumberLiteral => "number_literal",
    NumericLiteral => "numeric_literal",
    Option => "option",
    ParamRef => "param_ref",
    PreferredUnsigned => "preferred_unsigned",
    Prelude => "prelude",
    ProjectDependency => "project_dependency",
    ProjectName => "project_name",
    ProjectPackage => "project_package",
    Provide => "provide",
    ProvideOne => "provide_one",
    ProvidedBy => "provided_by",
    ReflectedField => "reflected_field",
    ReflectedVariant => "reflected_variant",
    Report => "report",
    RequirementRef => "requirement_ref",
    Resource => "resource",
    Result => "result",
    ScopeEffect => "scope_effect",
    ScopeExport => "scope_export",
    ScopeImport => "scope_import",
    ScopeOperations => "scope_operations",
    TextLiteral => "text_literal",
    TypeRef => "type_ref",
    Widen => "widen",
    Within => "within",
    Satisfy => "satisfy",
    WithoutErrors => "without_errors",
}

/// The role named by a `compiler::lang` annotation in `annotations`, if it is a known role.
pub(super) fn role_of(annotations: &[Annotation]) -> Option<Role> {
    super::core::annotation(annotations, ATTRIBUTE).and_then(Role::parse)
}

pub(super) fn is_prelude(ast: &crate::ast::SourceFile) -> bool {
    ast.inner_annotations
        .iter()
        .any(|item| role_of(std::slice::from_ref(&item.annotation)) == Some(Role::Prelude))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ReferenceKind {
    Module,
    Type,
    Callable,
    Parameter,
    Diagnostic,
    Lint,
    Requirement,
}

impl ReferenceKind {
    pub(super) fn role(self) -> &'static str {
        match self {
            Self::Module => "module_ref",
            Self::Type => "type_ref",
            Self::Callable => "callable_ref",
            Self::Parameter => "param_ref",
            Self::Diagnostic => "diagnostic_ref",
            Self::Lint => "lint_ref",
            Self::Requirement => "requirement_ref",
        }
    }

    pub(super) fn from_role(role: Role) -> Option<Self> {
        Some(match role {
            Role::ModuleRef => Self::Module,
            Role::TypeRef => Self::Type,
            Role::CallableRef => Self::Callable,
            Role::ParamRef => Self::Parameter,
            Role::DiagnosticRef => Self::Diagnostic,
            Role::LintRef => Self::Lint,
            Role::RequirementRef => Self::Requirement,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LangItem {
    Result,
    Report,
    Exit,
    Cause,
    Iterator,
    Iterable,
    Option,
    Collection,
    FromElements,
    FromEntries,
    Equatable,
    Hashable,
    Display,
    InterpolationBuilder,
    FromInterpolation,
    InterpolationSegments,
    Debug,
    Entry,
    NonSuspending,
    Infallible,
    ContractCallCount,
    ContractOutcome,
    ContractTypeTest,
    ProjectName,
    TextLiteral,
    CharLiteral,
    BytesLiteral,
    IntegerLiteral,
    NumberLiteral,
    Resource,
    CodeObject,
    ReflectedField,
    ReflectedVariant,
    FieldRef,
    ErrorsOf,
    WithoutErrors,
    Satisfy,
    Reference(ReferenceKind),
}

impl LangItem {
    pub(super) const LITERAL_INPUTS: [Self; 5] = [
        Self::TextLiteral,
        Self::CharLiteral,
        Self::BytesLiteral,
        Self::IntegerLiteral,
        Self::NumberLiteral,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Result => "result",
            Self::Report => "report",
            Self::Exit => "exit",
            Self::Cause => "cause",
            Self::Iterator => "iterator",
            Self::Iterable => "iterable",
            Self::Option => "option",
            Self::Collection => "collection",
            Self::FromElements => "from_elements",
            Self::FromEntries => "from_entries",
            Self::Equatable => "equatable",
            Self::Hashable => "hashable",
            Self::Display => "display",
            Self::InterpolationBuilder => "interpolation_builder",
            Self::FromInterpolation => "from_interpolation",
            Self::InterpolationSegments => "interpolation_segments",
            Self::Debug => "debug",
            Self::Entry => "entry",
            Self::NonSuspending => "non_suspending",
            Self::Infallible => "infallible",
            Self::ContractCallCount => "contract_call_count",
            Self::ContractOutcome => "contract_outcome",
            Self::ContractTypeTest => "contract_type_test",
            Self::ProjectName => "project_name",
            Self::TextLiteral => "text_literal",
            Self::CharLiteral => "char_literal",
            Self::BytesLiteral => "bytes_literal",
            Self::IntegerLiteral => "integer_literal",
            Self::NumberLiteral => "number_literal",
            Self::Resource => "resource",
            Self::CodeObject => "code_object",
            Self::ReflectedField => "reflected_field",
            Self::ReflectedVariant => "reflected_variant",
            Self::FieldRef => "field_ref",
            Self::ErrorsOf => "errors_of",
            Self::WithoutErrors => "without_errors",
            Self::Satisfy => "satisfy",
            Self::Reference(kind) => kind.role(),
        }
    }

    pub(super) fn is_opaque(role: Role) -> bool {
        matches!(
            Self::from_role(role),
            Some(
                Self::ContractTypeTest
                    | Self::ProjectName
                    | Self::TextLiteral
                    | Self::CharLiteral
                    | Self::BytesLiteral
                    | Self::IntegerLiteral
                    | Self::NumberLiteral
                    | Self::Resource
                    | Self::CodeObject
                    | Self::FieldRef
                    | Self::ErrorsOf
                    | Self::WithoutErrors
                    | Self::Satisfy
            )
        )
    }

    fn from_role(role: Role) -> Option<Self> {
        Some(match role {
            Role::Result => Self::Result,
            Role::Report => Self::Report,
            Role::Exit => Self::Exit,
            Role::Cause => Self::Cause,
            Role::Iterator => Self::Iterator,
            Role::Iterable => Self::Iterable,
            Role::Option => Self::Option,
            Role::Collection => Self::Collection,
            Role::FromElements => Self::FromElements,
            Role::FromEntries => Self::FromEntries,
            Role::Equatable => Self::Equatable,
            Role::Hashable => Self::Hashable,
            Role::Display => Self::Display,
            Role::InterpolationBuilder => Self::InterpolationBuilder,
            Role::FromInterpolation => Self::FromInterpolation,
            Role::InterpolationSegments => Self::InterpolationSegments,
            Role::Debug => Self::Debug,
            Role::Entry => Self::Entry,
            Role::NonSuspending => Self::NonSuspending,
            Role::Infallible => Self::Infallible,
            Role::ContractCallCount => Self::ContractCallCount,
            Role::ContractOutcome => Self::ContractOutcome,
            Role::ContractTypeTest => Self::ContractTypeTest,
            Role::ProjectName => Self::ProjectName,
            Role::TextLiteral => Self::TextLiteral,
            Role::CharLiteral => Self::CharLiteral,
            Role::BytesLiteral => Self::BytesLiteral,
            Role::IntegerLiteral => Self::IntegerLiteral,
            Role::NumberLiteral => Self::NumberLiteral,
            Role::Resource => Self::Resource,
            Role::CodeObject => Self::CodeObject,
            Role::ReflectedField => Self::ReflectedField,
            Role::ReflectedVariant => Self::ReflectedVariant,
            Role::FieldRef => Self::FieldRef,
            Role::ErrorsOf => Self::ErrorsOf,
            Role::WithoutErrors => Self::WithoutErrors,
            Role::Satisfy => Self::Satisfy,
            role => Self::Reference(ReferenceKind::from_role(role)?),
        })
    }

    fn accepts(self, ty: &Type, file: usize) -> bool {
        let (key, arity) = match (self, ty) {
            (
                Self::Result
                | Self::Report
                | Self::Exit
                | Self::Cause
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
                | Self::Display
                | Self::InterpolationBuilder
                | Self::FromInterpolation
                | Self::InterpolationSegments
                | Self::Debug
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
                | Self::CharLiteral
                | Self::BytesLiteral
                | Self::IntegerLiteral
                | Self::NumberLiteral
                | Self::Resource
                | Self::CodeObject
                | Self::FieldRef
                | Self::ErrorsOf
                | Self::WithoutErrors
                | Self::Satisfy,
                Type::Opaque(shape),
            ) => (shape.key, shape.arity),
            (Self::Reference(kind), Type::EntityRef(actual, key)) if kind == *actual => (*key, 0),
            _ => return false,
        };
        let expected_arity = match self {
            Self::Result | Self::Entry | Self::Exit | Self::Satisfy => 2,
            Self::FromElements
            | Self::FromEntries
            | Self::Equatable
            | Self::Hashable
            | Self::Display
            | Self::InterpolationBuilder
            | Self::FromInterpolation
            | Self::InterpolationSegments
            | Self::Debug
            | Self::NonSuspending
            | Self::Infallible
            | Self::ContractCallCount
            | Self::ContractOutcome
            | Self::ContractTypeTest
            | Self::ProjectName
            | Self::TextLiteral
            | Self::CharLiteral
            | Self::BytesLiteral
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
    pub(super) fn from_role(role: Role) -> Option<Self> {
        match role {
            Role::Equals => Some(Self::Equals),
            Role::LessThan => Some(Self::LessThan),
            _ => None,
        }
    }
}

/// Callable roles used by semantic analysis independently of the execution hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CallableRole {
    NumericLiteral,
    DefaultTextLiteral,
    DefaultCharLiteral,
    DefaultBytesLiteral,
    DocumentationLiteral,
    IteratorNext,
    Widen,
    Convert,
    Narrow,
    Provide,
    ProvideOne,
    MemberwiseInitializer,
}

impl CallableRole {
    pub(super) fn resolve(annotations: &[Annotation], model: &mut SemanticModel) -> Option<Self> {
        let name = super::core::annotation(annotations, ATTRIBUTE)?;
        let role = match Role::parse(name) {
            Some(Role::IteratorNext) => Self::IteratorNext,
            Some(Role::Widen) => Self::Widen,
            Some(Role::Convert) => Self::Convert,
            Some(Role::Narrow) => Self::Narrow,
            Some(Role::Provide) => Self::Provide,
            Some(Role::ProvideOne) => Self::ProvideOne,
            Some(Role::MemberwiseInitializer) => Self::MemberwiseInitializer,
            Some(Role::NumericLiteral) => Self::NumericLiteral,
            Some(Role::DefaultTextLiteral) => Self::DefaultTextLiteral,
            Some(Role::DefaultCharLiteral) => Self::DefaultCharLiteral,
            Some(Role::DefaultBytesLiteral) => Self::DefaultBytesLiteral,
            Some(Role::DocumentationLiteral) => Self::DocumentationLiteral,
            _ => {
                let annotation = annotations
                    .iter()
                    .find(|item| item.name.text == ATTRIBUTE)?;
                model.report(
                    Code::LangItem,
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
                        role_of(&item.annotations).is_some_and(|role| {
                            ReferenceKind::from_role(role).is_some() || LangItem::is_opaque(role)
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
                        Code::LangItem,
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
            Code::LangItem,
            "a lang item role must be a string literal".into(),
            annotation.name.span.clone(),
        );
        return None;
    };
    let spelling = value.text.trim_matches('"');
    let role = Role::parse(spelling).and_then(LangItem::from_role);
    if role.is_none() {
        model.report(
            Code::LangItem,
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
    model.report(Code::LangItem, message.into(), annotation.name.span.clone());
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use indoc::indoc;

    use crate::test_support::Analyzed;

    const LOOP: &str = indoc! {r#"
        fn sum() -> Int {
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
            .find(|diagnostic| diagnostic.code == Code::LangItem)
            .unwrap();
        assert_eq!(missing.message, "missing bundled lang item `iterable`");
        assert_eq!(&LOOP[missing.span.clone()], "[1, 2]");
    }
}
