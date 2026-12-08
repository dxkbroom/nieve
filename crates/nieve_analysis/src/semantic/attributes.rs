use std::sync::Arc;

use crate::ast::{
    Annotation, AnnotationContent, Argument, AttributeDeclaration, CallablePhase, Expr, Literal,
    ParameterLabel, SourceFile,
};
use nieve_base::Name;

use super::{
    DefKey, ItemKey, SemanticModel, Type, core, def_key::ItemKind, literals::string_value,
    module::Modules, records::TypeScope, source_text::Input, types::Primitive,
};

const DOCUMENTATION_ROLE: &str = "documentation";

/// The two literal forms understood by the annotation bootstrap.
#[derive(Clone, Copy)]
enum TextArgument {
    Markdown([Name; 2]),
    String,
}

impl TextArgument {
    fn name(self) -> &'static str {
        match self {
            Self::Markdown(_) => "Markdown",
            Self::String => "String",
        }
    }

    fn example(self, contents: &str) -> String {
        match self {
            Self::Markdown([name, _]) => format!("#:{name}(\"{contents}\")"),
            Self::String => format!("\"{contents}\""),
        }
    }
}

/// The signature, annotation spellings, and supported argument from the bundled declaration.
pub(crate) struct DocumentationSignature {
    names: [String; 3],
    parameter: String,
    argument: TextArgument,
}

impl DocumentationSignature {
    pub(super) fn declared(
        module: &str,
        item: &AttributeDeclaration,
        literal: Option<[Name; 2]>,
    ) -> Option<Self> {
        let namespace = module.strip_prefix("lang::")?;
        let [parameter] = item.parameters.as_slice() else {
            return None;
        };
        if !item.public
            || !item.type_parameters.is_empty()
            || item.return_type.is_some()
            || item.body.is_some()
            || !matches!(parameter.external_label, ParameterLabel::Positional(_))
            || parameter.mutable
            || parameter.default.is_some()
        {
            return None;
        }
        let binding = parameter.binding.as_ref()?;
        let (ty, []) = parameter.ty.as_ref()?.named()? else {
            return None;
        };
        let argument = match ty.text.as_str() {
            "Markdown" => TextArgument::Markdown(literal?),
            "String" => TextArgument::String,
            _ => return None,
        };
        let name = item.name.text;
        let short = format!("{namespace}::{name}");
        let legacy = format!("nv::{short}");
        let qualified = format!("nv::{module}::{name}");
        Some(Self {
            names: [short, legacy, qualified],
            parameter: format!("_ {}: {}", binding.text, argument.name()),
            argument,
        })
    }

    pub(crate) fn names(&self, qualified: bool) -> impl Iterator<Item = &str> {
        self.names
            .iter()
            .take(if qualified { self.names.len() } else { 1 })
            .map(String::as_str)
    }

    pub(crate) fn signature(&self, name: &str) -> String {
        format!("attribute {name}({})", self.parameter)
    }

    pub(crate) fn snippet(&self) -> String {
        self.argument.example("$1")
    }

    pub(super) fn matches(&self, item: &Annotation) -> bool {
        self.names
            .iter()
            .any(|name| name == item.name.text.as_str())
    }

    pub(super) fn literal<'a>(&self, item: &'a Annotation) -> Option<&'a Literal> {
        match (self.argument, &item.content) {
            (TextArgument::Markdown(names), AnnotationContent::Arguments(arguments)) => {
                let [
                    Argument {
                        label: None,
                        value:
                            Some(Expr::TypedLiteral {
                                target,
                                type_arguments: None,
                                arguments,
                                ..
                            }),
                        ..
                    },
                ] = arguments.as_slice()
                else {
                    return None;
                };
                if !names.contains(&target.text) {
                    return None;
                }
                match arguments.as_slice() {
                    [
                        Argument {
                            label: None,
                            value: Some(Expr::String(literal)),
                            ..
                        },
                    ] => Some(literal),
                    _ => None,
                }
            }
            (TextArgument::String, AnnotationContent::String(literal)) => Some(literal),
            _ => None,
        }
    }

    pub(super) fn argument_error(&self) -> String {
        format!(
            "expected a {} literal such as `{}` for `{}`",
            self.argument.name(),
            self.argument.example("Description"),
            self.names[0],
        )
    }

    pub(super) fn documentation(&self, annotations: &[Annotation]) -> Option<String> {
        annotations
            .iter()
            .filter(|item| self.matches(item))
            .find_map(|item| string_value(&self.literal(item)?.text))
    }
}

pub(super) struct DocumentationAttribute {
    pub(super) key: ItemKey,
    pub(super) signature: DocumentationSignature,
}

pub(super) fn is_documentation_role(item: &AttributeDeclaration) -> bool {
    core::annotation(&item.annotations, super::lang::ATTRIBUTE) == Some(DOCUMENTATION_ROLE)
}

/// The documentation literal name is needed before the bundled scopes have been checked.
pub(super) fn documentation_literal<'a>(
    modules: impl IntoIterator<Item = (&'a str, &'a SourceFile)>,
) -> Option<[Name; 2]> {
    modules.into_iter().find_map(|(module, ast)| {
        let function = ast.functions.iter().find(|function| {
            function.phase == CallablePhase::Literal
                && core::annotation(&function.annotations, super::lang::ATTRIBUTE)
                    == Some(super::lang::DOCUMENTATION_LITERAL_ROLE)
        })?;
        let name = function.name.as_ref()?.text;
        Some([name, Name::new(&format!("nv::{module}::{name}"))])
    })
}

pub(super) fn collect(
    files: &[Input<'_>],
    modules: &Modules,
    types: &[TypeScope],
    models: &mut [SemanticModel],
) {
    let mut documentation = None;
    let literal = documentation_literal(modules.bundled_first().filter_map(|file| {
        modules
            .has_permission(file, nieve_syntax::ProjectPermission::LangItems)
            .then_some((core::SOURCES[modules.core_module(file)?].0, files[file].0))
    }));
    for (file, (ast, _)) in files.iter().enumerate() {
        let model = &mut models[file];
        for item in &ast.attributes {
            let module = modules.core_module(file).filter(|_| {
                modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems)
            });
            let diagnostic = match (module, is_documentation_role(item)) {
                (Some(module), true) => {
                    if let Some(signature) =
                        DocumentationSignature::declared(core::SOURCES[module].0, item, literal)
                        && documentation.is_none()
                        && let Some(ty) = item.parameters[0].ty.as_ref()
                        && argument_type_matches(
                            signature.argument,
                            model.resolve_type(ty, &[], None, &types[file]),
                        )
                    {
                        let key = ItemKey::new(file, ItemKind::Attribute, item.name.text, 0);
                        documentation =
                            Some((Arc::new(DocumentationAttribute { key, signature }), item));
                        continue;
                    }
                    "the documentation role requires exactly one public attribute with a positional text parameter"
                }
                (None, true) => "only the bundled package can declare lang items",
                (_, false) => continue,
            };
            model.report(
                "nv::semantic::attribute_declaration",
                diagnostic.into(),
                item.name.span.clone(),
            );
        }
    }
    let Some((documentation, declaration)) = documentation else {
        return;
    };
    for (file, (ast, _)) in files.iter().enumerate() {
        let model = &mut models[file];
        model.doc_attribute = Some(Arc::clone(&documentation));
        for (name, kind, annotations) in ast
            .enums
            .iter()
            .map(|item| (item.name.as_ref(), ItemKind::Enum, &item.annotations))
            .chain(
                ast.structs
                    .iter()
                    .map(|item| (item.name.as_ref(), ItemKind::Struct, &item.annotations)),
            )
            .chain(
                ast.traits
                    .iter()
                    .map(|item| (Some(&item.name), ItemKind::Trait, &item.annotations)),
            )
        {
            core::check_documentation(annotations, model);
            if let Some(name) = name
                && let Some(text) = model.annotation_documentation(annotations)
            {
                let key = DefKey::Item(ItemKey::new(file, kind, name.text, 0));
                model.documentation.entry(key).or_insert(text);
            }
        }
    }
    let model = &mut models[documentation.key.file.index()];
    core::check_annotations(&declaration.annotations, &[super::lang::ATTRIBUTE], model);
    if let Some(text) = model.annotation_documentation(&declaration.annotations) {
        model
            .documentation
            .insert(DefKey::Item(documentation.key), text);
    }
}

fn argument_type_matches(argument: TextArgument, ty: Option<Type>) -> bool {
    matches!(
        (argument, ty),
        (TextArgument::Markdown(_), Some(Type::Struct(_)))
            | (TextArgument::String, Some(Type::Builtin(Primitive::String)))
    )
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::{FileId, SymbolKind, test_support::Analyzed};

    #[test]
    fn bare_string_values_follow_the_declared_interpreter() {
        use super::super::constant::ConstValue;

        let mut analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: String);
            #[label("ready")]
            function run() -> Unit {}
        "#});
        let check = |analyzed: &Analyzed, expected: &str| {
            assert!(
                analyzed.diagnostics().is_empty(),
                "{:?}",
                analyzed.diagnostics()
            );
            assert!(matches!(
                analyzed.model().attribute_values.as_slice(),
                [(_, stored)] if matches!(
                    &stored.value, ConstValue::Record { fields, .. } if matches!(
                        fields.as_slice(), [(_, ConstValue::String(text))] if text == expected
                    )
                )
            ));
        };
        check(&analyzed, "ready");
        analyzed.edit_bundled(|source| {
            source.replace(
                indoc! {r#"
                    pub literal String(_ source: nv::lang::literals::TextLiteral) -> String {
                        nv::lang::literals::decode_text(source)
                    }
                "#},
                indoc! {r#"
                    pub literal String(_ source: nv::lang::literals::TextLiteral) -> String {
                        let text = nv::lang::literals::decode_text(source);
                        nv::op::concat(text, text)
                    }
                "#},
            )
        });
        check(&analyzed, "readyready");
    }

    #[test]
    fn stores_the_value_of_a_resolved_constant_expression() {
        use super::super::constant::ConstValue;

        let analyzed = Analyzed::source(include_str!(
            "../../../../examples/semantics/valid/constant_attribute_control_flow.nv"
        ));
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        assert!(matches!(
            analyzed.model().attribute_values.as_slice(),
            [(_, stored)] if matches!(
                &stored.value, ConstValue::Record { fields, .. } if matches!(
                    fields.as_slice(), [(_, ConstValue::Integer { negative: false, magnitude: 12 })]
                )
            )
        ));
    }

    #[test]
    fn rejects_calls_that_resolve_to_a_runtime_override() {
        let analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: Int);
            function add(_ left: Int, _ right: Int) -> Int { left }
            #[label(add(1, 2))]
            function count() -> Int { 4 }
        "#});
        assert!(
            analyzed
                .diagnostics()
                .iter()
                .any(|d| d.code == "nv::annotation::non_constant_argument")
        );
    }

    #[test]
    fn uses_an_imported_attribute_and_public_constant() {
        let source = indoc! {r#"
            #![scope::import(app::tags, members: [label])]

            #[label(app::tags::LABEL)]
            function count() -> Int { 4 }
        "#};
        let tags = indoc! {r#"
            #[meta::targets([.Function])]
            pub attribute label<T>(_ value: T);
            pub const LABEL: String = "count";
        "#};
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                ("/app/src/main.nv", source),
                ("/app/src/tags.nv", tags),
            ],
            "/app",
        );
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let offset = source.find("#[label").unwrap() + 4;
        let (file, declaration) = analyzed
            .analysis()
            .symbol_at(FileId::new(0), offset)
            .unwrap();
        assert_eq!(file, analyzed.file("src/tags.nv"));
        assert_eq!(declaration.kind, SymbolKind::Attribute);
        assert_eq!(declaration.signature, "pub attribute label<T>(_ value: T);");
        assert!(
            analyzed
                .completions(offset)
                .iter()
                .any(|item| item.name == "label")
        );
        let (_, stored) = analyzed
            .model()
            .attribute_values
            .iter()
            .find(|(_, application)| application.attribute.name == "label")
            .expect("the imported attribute was checked");
        assert!(matches!(
            &stored.value, super::super::constant::ConstValue::Record { fields, .. }
            if matches!(fields.as_slice(),
                [(_, super::super::constant::ConstValue::String(value))] if value == "count"
            )
        ));
    }

    #[test]
    fn checks_constant_arguments_and_ambiguous_overloads() {
        let analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: Int | String);
            attribute label(_ value: Int | Bool);
            attribute note(_ value: String);
            function value() -> String { "runtime" }

            #[label(1)]
            #[note(value())]
            function sample() -> Int { 4 }
        "#});
        let diagnostics = analyzed.diagnostics();
        assert_eq!(
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>(),
            [
                "nv::semantic::ambiguous_call",
                "nv::annotation::non_constant_argument"
            ]
        );
    }

    #[test]
    fn documentation_check_hover_and_completion_follow_the_declaration() {
        let source = indoc! {r#"
            #[nv::lang::meta::doc("Files to scan.")]
            function count() -> Int { 1 }
        "#};
        let mut analyzed = Analyzed::source(source);
        assert_eq!(analyzed.diagnostics()[0].code, "nv::semantic::annotation");

        analyzed.edit_bundled(|source| {
            source.replace(
                "attribute doc(_ text: Markdown)",
                "attribute doc(_ prose: String)",
            )
        });
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let offset = source.find("::doc").unwrap() + 2;
        let (file, declaration) = analyzed
            .analysis()
            .symbol_at(FileId::new(0), offset)
            .unwrap();
        assert_eq!(file, analyzed.file("src/lang/meta.nv"));
        assert_eq!(declaration.kind, SymbolKind::Attribute);
        assert_eq!(declaration.signature, "pub attribute doc(_ prose: String);");
        let completions = analyzed.completions(offset + "doc".len());
        assert_eq!(
            completions[0].signature,
            "attribute nv::lang::meta::doc(_ prose: String)"
        );
        assert_eq!(
            analyzed
                .symbol_at(source.find("count").unwrap())
                .unwrap()
                .documentation
                .as_deref(),
            Some("Files to scan."),
        );
    }
}
