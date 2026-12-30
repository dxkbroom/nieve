use std::sync::Arc;

use crate::ast::{Annotation, AttributeDeclaration, CallablePhase, ParameterLabel, SourceFile};
use nieve_base::Name;

use super::{
    ItemKey, ItemKind, SemanticModel, Type, core, module::Modules, records::TypeScope,
    source_text::Input, types::Primitive,
};
use crate::Code;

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

/// The annotation spellings and argument form of the bundled documentation attribute.
pub(crate) struct DocumentationSignature {
    names: Vec<String>,
    argument: TextArgument,
}

impl DocumentationSignature {
    /// Read the declaration with the `documentation` role. The argument form follows the
    /// resolved parameter type: a struct is written with the documentation literal and `String`
    /// with a quoted string. The spellings follow the bundled path rule.
    pub(super) fn declared(
        module: &str,
        item: &AttributeDeclaration,
        literal: Option<[Name; 2]>,
        parameter_type: Option<Type>,
    ) -> Option<Self> {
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
        let argument = match parameter_type? {
            Type::Struct(_) => TextArgument::Markdown(literal?),
            Type::Builtin(Primitive::String) => TextArgument::String,
            _ => return None,
        };
        let mut prefixes = super::module::bundled_prefixes(module);
        // The short spelling comes first, so messages name the form completion offers.
        if prefixes.len() > 1 {
            prefixes.swap(0, 1);
        }
        Some(Self {
            names: prefixes
                .into_iter()
                .map(|prefix| format!("{prefix}::{}", item.name.text))
                .collect(),
            argument,
        })
    }

    pub(crate) fn snippet(&self) -> String {
        self.argument.example("$1")
    }

    pub(super) fn matches(&self, item: &Annotation) -> bool {
        self.names
            .iter()
            .any(|name| name == item.name.text.as_str())
    }

    pub(super) fn argument_error(&self) -> String {
        format!(
            "expected a {} literal such as `{}` for `{}`",
            self.argument.name(),
            self.argument.example("Description"),
            self.names[0],
        )
    }
}

pub(super) struct DocumentationAttribute {
    pub(super) key: ItemKey,
    pub(super) signature: DocumentationSignature,
}

pub(super) fn is_documentation_role(item: &AttributeDeclaration) -> bool {
    super::lang::role_of(&item.annotations) == Some(super::lang::Role::Documentation)
}

/// The documentation literal name is needed before the bundled scopes have been checked.
pub(super) fn documentation_literal<'a>(
    modules: impl IntoIterator<Item = (&'a str, &'a SourceFile)>,
) -> Option<[Name; 2]> {
    modules.into_iter().find_map(|(module, ast)| {
        let function = ast.functions.iter().find(|function| {
            function.phase == CallablePhase::Literal
                && super::lang::role_of(&function.annotations)
                    == Some(super::lang::Role::DocumentationLiteral)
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
                    let parameter_type = item
                        .parameters
                        .first()
                        .and_then(|parameter| parameter.ty.as_ref())
                        .and_then(|ty| model.resolve_type(ty, &[], None, &types[file]));
                    if let Some(signature) = DocumentationSignature::declared(
                        core::SOURCES[module].0,
                        item,
                        literal,
                        parameter_type,
                    ) && documentation.is_none()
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
                Code::AttributeDeclaration,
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
        for annotations in ast
            .enums
            .iter()
            .map(|item| &item.annotations)
            .chain(ast.structs.iter().map(|item| &item.annotations))
            .chain(ast.traits.iter().map(|item| &item.annotations))
        {
            core::check_documentation(annotations, model);
        }
    }
    let model = &mut models[documentation.key.file.index()];
    core::check_annotations(&declaration.annotations, &[super::lang::ATTRIBUTE], model);
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use indoc::indoc;

    use crate::{FileId, SymbolKind, test_support::Analyzed};

    #[test]
    fn bare_string_values_follow_the_declared_interpreter() {
        use super::super::constant::ConstValue;

        let mut analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: String);
            #[label("ready")]
            fn run() -> Unit {}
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
    fn evaluates_the_verified_local_override_in_attribute_arguments() {
        let analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: Int) -> Int {
                match value {
                    1 -> value,
                    _ -> divide(1, 0),
                }
            }
            fn add(_ left: Int, _ right: Int) -> Int { left }
            #[label(add(1, 2))]
            fn count() -> Int { 4 }
        "#});
        let diagnostics = analyzed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, Code::ShadowsPrelude);
    }

    #[test]
    fn uses_an_imported_attribute_and_public_constant() {
        let source = indoc! {r#"
            #![scope::import(app::tags, members: [label])]

            #[label(app::tags::LABEL)]
            fn count() -> Int { 4 }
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
    fn resolves_shorthand_attribute_variants_without_the_enum_in_scope() {
        let source = indoc! {r#"
            #![scope::import(app::tones, members: [sound])]

            #[sound(.Loud)]
            fn speak() -> Int { 4 }
        "#};
        let tones = indoc! {r#"
            pub enum Tone {
                Soft,
                /// A sound that carries.
                Loud,
            }

            #[meta::targets([.Function])]
            pub attribute sound(_ tone: Tone);
        "#};
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                ("/app/src/main.nv", source),
                ("/app/src/tones.nv", tones),
            ],
            "/app",
        );
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let offset = source.find(".Loud").unwrap() + 1;
        let (file, declaration) = analyzed
            .analysis()
            .symbol_at(FileId::new(0), offset)
            .unwrap();
        assert_eq!(file, analyzed.file("src/tones.nv"));
        assert_eq!(declaration.kind, SymbolKind::Enum);
        assert_eq!(declaration.signature, "Tone::Loud");
        assert_eq!(
            declaration.documentation.as_deref(),
            Some("A sound that carries.")
        );
        let span = source.find("Loud").unwrap();
        assert!(
            analyzed
                .references_at(offset, true)
                .contains(&(span..span + "Loud".len()))
        );
    }

    #[test]
    fn checks_constant_arguments_and_ambiguous_overloads() {
        let analyzed = Analyzed::source(indoc! {r#"
            attribute label(_ value: Int | String);
            attribute label(_ value: Int | Bool);
            attribute note(_ value: String);
            fn value() -> String effects suspend { "runtime" }

            #[label(1)]
            #[note(value())]
            fn sample() -> Int { 4 }
        "#});
        let diagnostics = analyzed.diagnostics();
        assert_eq!(
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>(),
            [Code::AmbiguousCall, Code::AnnotationNonConstantArgument]
        );
    }

    #[test]
    fn resolves_contract_argument_symbols() {
        let source = indoc! {r#"
            #[contract::implies(when: .Returned(true), condition: is<Int>(value))]
            fn integer(_ value: Any) -> Bool { is<Int>(value) }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(analyzed.diagnostics().is_empty());
        let contract = analyzed.file("lang/contract.nv");
        for (token, expected) in [("Returned", "Returned(Bool)"), ("is<Int>", "fn is")] {
            let (file, symbol) = analyzed
                .analysis()
                .symbol_at(nieve_base::FileId::new(0), source.find(token).unwrap() + 1)
                .unwrap();
            assert_eq!(file, contract);
            assert!(symbol.signature.contains(expected), "{}", symbol.signature);
        }
    }

    #[test]
    fn formats_the_stored_contract_in_declaration_hover() {
        let source = indoc! {r#"
            #[contract::calls_in_place(action, count: .ExactlyOnce)]
            fn run(_ action: fn() -> Unit) -> Unit {
                action();
            }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let declaration = analyzed.symbol_at(source.find("run(").unwrap()).unwrap();
        assert_eq!(
            declaration.signature,
            "#[contract::calls_in_place(action, count: .ExactlyOnce)] fn run(_ action: fn() -> Unit) -> Unit"
        );
    }

    #[test]
    fn documentation_is_read_from_the_evaluated_attribute() {
        let source = indoc! {r#"
            pub const DESCRIPTION = #:md("Expanded **documentation**.");
            #[meta::doc(DESCRIPTION)]
            fn describe() -> Unit {}
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let declaration = analyzed
            .symbol_at(source.find("describe").unwrap())
            .unwrap();
        assert_eq!(
            declaration.documentation.as_deref(),
            Some("Expanded **documentation**.")
        );
    }

    #[test]
    fn doc_comments_supply_multiline_markdown() {
        let source = indoc! {r#"
            //// Ordinary comment.
            /// A **documented** function.
            ///
            /// Includes "quotes" and \(literal text).
            fn describe() -> Unit {}
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let declaration = analyzed
            .symbol_at(source.find("describe").unwrap())
            .unwrap();
        assert_eq!(
            declaration.documentation.as_deref(),
            Some("A **documented** function.\n\nIncludes \"quotes\" and \\(literal text).")
        );
    }

    #[test]
    fn documentation_check_hover_and_completion_follow_the_declaration() {
        let source = indoc! {r#"
            #[nv::lang::meta::doc("Files to scan.")]
            fn count() -> Int { 1 }
        "#};
        let mut analyzed = Analyzed::source(source);
        assert_eq!(analyzed.diagnostics()[0].code, Code::Annotation);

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
            "pub attribute doc(_ prose: String);"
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
