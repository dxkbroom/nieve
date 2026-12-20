//! `diagnostic` declarations and the `lint::allow`, `lint::warn` and `lint::deny` attributes that
//! change the level a lint is reported at.

use std::{collections::HashMap, ops::Range};

use nieve_base::{Diagnostic, Name};

use super::{
    model::{Declaration, DefKey, ItemKey, ItemKind, SemanticModel, SymbolKind},
    module::normalize,
    source_text::Input,
};
use crate::{Code, Level};

/// The module whose `diagnostic` declarations define the analyzer's codes, one per domain.
pub(crate) const DOMAIN_MODULES: &str = "nv::lang::diagnostics";

/// Declare every `diagnostic` item. A user package may declare its own; only the analyzer's
/// declarations under [`DOMAIN_MODULES`] are reported or named by a `LintRef`.
pub(super) fn declare(files: &[Input<'_>], models: &mut [SemanticModel]) {
    for (file, (ast, _)) in files.iter().enumerate() {
        let mut ordinals = HashMap::<Name, usize>::new();
        for item in &ast.diagnostics {
            let ordinal = ordinals.entry(item.name.text).or_default();
            if *ordinal > 0 {
                models[file]
                    .diagnostics
                    .push(Code::DuplicateDeclaration.diagnostic(
                        format!("diagnostic `{}` is already declared", item.name.text),
                        item.name.span.clone(),
                    ));
            }
            let key = ItemKey::new(file, ItemKind::Diagnostic, item.name.text, *ordinal);
            *ordinal += 1;
            models[file].declarations.push(Declaration {
                id: DefKey::Item(key),
                span: item.name.span.clone(),
                signature: format!(
                    "{}diagnostic {};",
                    if item.public { "pub " } else { "" },
                    item.name.text
                )
                .into(),
                kind: SymbolKind::Diagnostic,
            });
        }
    }
}

/// The declaration a code was generated from, given the file of its domain module.
pub(super) fn declaration(module: nieve_base::FileId, code: Code) -> DefKey {
    DefKey::Item(ItemKey::new(
        module.index(),
        ItemKind::Diagnostic,
        Name::new(code.name()),
        0,
    ))
}

/// A lint attribute and the source it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LintDirective {
    /// The annotation's own span (for reporting).
    attribute: Range<usize>,
    /// The source the attribute applies to.
    covers: Range<usize>,
    code: Code,
    level: Level,
}

/// Report each lint at the level of the innermost lint attribute that names it and covers it,
/// or at its declared level, and drop lints that end up allowed. Errors are never changed.
///
/// `role` maps an attribute name as written to its `compiler::lang` role.
pub fn apply_levels(
    diagnostics: Vec<Diagnostic>,
    root: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Vec<Diagnostic> {
    let is_lint =
        |diagnostic: &Diagnostic| Code::of(diagnostic).filter(|code| code.level().is_lint());
    if !diagnostics
        .iter()
        .any(|diagnostic| is_lint(diagnostic).is_some())
    {
        return diagnostics;
    }
    let directives = directives(root, text, role);
    diagnostics
        .into_iter()
        .filter_map(|mut diagnostic| {
            let Some(code) = is_lint(&diagnostic) else {
                return Some(diagnostic);
            };
            let level = directives
                .iter()
                .filter(|directive| {
                    directive.code == code
                        && directive.covers.start <= diagnostic.span.start
                        && diagnostic.span.end <= directive.covers.end
                })
                .min_by_key(|directive| directive.covers.len())
                .map_or(code.level(), |directive| directive.level);
            diagnostic.severity = level.severity()?;
            Some(diagnostic)
        })
        .collect()
}

/// `#[lint::allow]` attributes that do not cover any lint diagnostic in `diagnostics`.
pub fn allows_without_effect(
    diagnostics: &[Diagnostic],
    root: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Vec<Range<usize>> {
    let directives = directives(root, text, role);
    directives
        .into_iter()
        .filter(|directive| directive.level == Level::Allow)
        .filter(|directive| {
            !diagnostics.iter().any(|diagnostic| {
                Code::of(diagnostic) == Some(directive.code)
                    && directive.covers.start <= diagnostic.span.start
                    && diagnostic.span.end <= directive.covers.end
            })
        })
        .map(|directive| directive.attribute)
        .collect()
}

fn directives(
    root: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Vec<LintDirective> {
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "annotation" | "inner_annotation") {
            if let Some(directive) = directive(node, text, role) {
                found.push(directive);
            }
            continue;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    found
}

fn directive(
    annotation: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Option<LintDirective> {
    let name = annotation.child_by_field_name("name")?;
    let level = match role(&normalize(text.get(name.byte_range())?))? {
        super::lang::Role::LintAllow => Level::Allow,
        super::lang::Role::LintWarn => Level::Warn,
        super::lang::Role::LintDeny => Level::Deny,
        _ => return None,
    };
    let arguments = annotation.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let first = arguments
        .named_children(&mut cursor)
        .find(|argument| argument.kind() == "argument")?;
    if first.child_by_field_name("label").is_some() {
        return None;
    }
    let lint = first.child_by_field_name("value")?;
    let code = Code::parse(&normalize(text.get(lint.byte_range())?))
        .filter(|code| code.level().is_lint())?;
    Some(LintDirective {
        attribute: annotation.byte_range(),
        covers: covered(annotation, text.len())?,
        code,
        level,
    })
}

/// The source an annotation applies to: the whole module for `#![...]`, the next statement for
/// an annotation inside a block or lambda body, and otherwise the annotated node.
fn covered(annotation: tree_sitter::Node<'_>, length: usize) -> Option<Range<usize>> {
    if annotation.kind() == "inner_annotation" {
        return Some(0..length);
    }
    let parent = annotation.parent()?;
    if !matches!(parent.kind(), "block" | "lambda_expression") {
        return Some(parent.byte_range());
    }
    let mut next = annotation.next_sibling();
    while let Some(node) =
        next.filter(|node| matches!(node.kind(), "annotation" | "comment" | "doc_comment"))
    {
        next = node.next_sibling();
    }
    let next = next?;
    if next.kind() == "{" {
        return Some(parent.byte_range());
    }
    Some(annotation.start_byte()..next.end_byte())
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::{Code, Severity, SymbolKind, test_support::Analyzed};

    fn reported(source: &str) -> Vec<(String, Severity)> {
        Analyzed::source(source)
            .diagnostics()
            .into_iter()
            .map(|diagnostic| {
                assert_eq!(diagnostic.code, Code::ConstantName, "{diagnostic:?}");
                (source[diagnostic.span].to_owned(), diagnostic.severity)
            })
            .collect()
    }

    #[test]
    fn the_innermost_lint_attribute_sets_the_level() {
        let source = indoc! {r#"
            #![lint::allow(nv::semantic::constant_name, reason: #:md("Generated names."))]

            const first_value = 1;

            #[lint::deny(nv::semantic::constant_name)]
            const second_value = 2;

            #[lint::warn(nv::semantic::constant_name)]
            function sample() -> Int {
                const third = first_value;
                #[lint::allow(nv::semantic::constant_name, reason: #:md("Mirrors a field."))]
                const fourth = second_value;
                const fifth = fourth;
                third
            }
        "#};
        assert_eq!(
            reported(source),
            [
                ("second_value".to_owned(), Severity::Error),
                ("third".to_owned(), Severity::Warning),
                ("fifth".to_owned(), Severity::Warning),
            ]
        );
    }

    #[test]
    fn lints_keep_their_declared_level_without_an_attribute() {
        assert_eq!(
            reported("const retry_count = 3;"),
            [("retry_count".to_owned(), Severity::Warning)]
        );
    }

    #[test]
    fn lint_attributes_cannot_name_errors_or_unknown_codes() {
        let analyzed = Analyzed::source(indoc! {r#"
            #[lint::allow(nv::semantic::unknown_name, reason: #:md("Errors stay errors."))]
            function first() -> Int { missing }

            #[lint::deny(nv::semantic::no_such_lint)]
            function second() -> Int { 2 }
        "#});
        let codes: Vec<_> = analyzed
            .diagnostics()
            .iter()
            .map(|diagnostic| Code::of(diagnostic).unwrap())
            .collect();
        assert_eq!(
            codes,
            [
                Code::UnknownName,
                Code::AnnotationNotALint,
                Code::AnnotationInvalidReference
            ]
        );
    }

    #[test]
    fn a_lint_reference_points_at_its_declaration() {
        let source = indoc! {r#"
            #[lint::warn(nv::semantic::constant_name)]
            const limit = 3;
        "#};
        let analyzed = Analyzed::source(source);
        let (file, symbol) = analyzed
            .analysis()
            .symbol_at(crate::FileId::new(0), source.find("constant_name").unwrap())
            .expect("a symbol at the lint name");
        assert_eq!(file, analyzed.file("lang/diagnostics/semantic.nv"));
        assert_eq!(symbol.kind, SymbolKind::Diagnostic);
        assert_eq!(symbol.signature, "pub diagnostic constant_name;");
        assert_eq!(
            symbol.documentation.as_deref(),
            Some(Code::ConstantName.documentation())
        );
    }

    #[test]
    fn diagnostic_declarations_take_documentation_and_a_level() {
        let source = indoc! {r#"
            #[meta::doc(#:md("A lookup took longer than its budget."))]
            #[diagnostic::level(.Warn)]
            pub diagnostic slow_lookup;

            #[diagnostic::level(3)]
            diagnostic unclear;
        "#};
        let analyzed = Analyzed::source(source);
        let codes: Vec<_> = analyzed
            .diagnostics()
            .iter()
            .map(|diagnostic| Code::of(diagnostic).unwrap())
            .collect();
        assert_eq!(codes, [Code::ArgumentType]);
        let symbol = analyzed
            .symbol_at(source.find("slow_lookup").unwrap())
            .expect("the declared diagnostic");
        assert_eq!(symbol.signature, "pub diagnostic slow_lookup;");
        assert_eq!(
            symbol.documentation.as_deref(),
            Some("A lookup took longer than its budget.")
        );
    }
}
