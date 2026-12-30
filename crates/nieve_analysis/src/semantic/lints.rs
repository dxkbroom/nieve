//! Diagnostic declarations, lint levels and scoped diagnostic expectations.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    SetLevel(Level),
    Expect,
}

/// A diagnostic attribute and the source it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Directive {
    /// The annotation's own span (for reporting).
    attribute: Range<usize>,
    /// The source the attribute applies to.
    covers: Range<usize>,
    code: Code,
    action: Action,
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
                .filter_map(|directive| {
                    let Action::SetLevel(level) = directive.action else {
                        return None;
                    };
                    (directive.code == code
                        && directive.covers.start <= diagnostic.span.start
                        && diagnostic.span.end <= directive.covers.end)
                        .then_some((directive.covers.len(), level))
                })
                .min_by_key(|(length, _)| *length)
                .map_or(code.level(), |(_, level)| level);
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
        .filter(|directive| directive.action == Action::SetLevel(Level::Allow))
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

/// Match after lint levels and syntax recovery. An occurrence belongs to at most
/// one expectation. Process narrower scopes first, then report unmet expectations
/// separately so an outer expectation cannot consume a failed assertion.
pub(crate) fn take_expected(
    diagnostics: &mut Vec<Diagnostic>,
    root: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Vec<Diagnostic> {
    if !text.contains("expect") {
        return Vec::new();
    }
    let mut directives = directives(root, text, role);
    directives.retain(|d| d.action == Action::Expect);
    directives.sort_by_key(|d| (d.covers.len(), d.attribute.start));
    let mut matched = Vec::new();
    let mut missing = Vec::new();
    for directive in directives {
        let code = directive.code;
        if let Some(index) = diagnostics.iter().position(|d| {
            d.code == code
                && directive.attribute.end <= d.span.start
                && d.span.end <= directive.covers.end
        }) {
            matched.push(diagnostics.remove(index));
        } else {
            missing.push(Code::AnnotationUnmetExpectation.diagnostic(
                format!(
                    "expected `{}` on this statement or declaration",
                    code.as_str()
                ),
                directive.attribute,
            ));
        }
    }
    if !missing.is_empty() {
        diagnostics.extend(missing);
        diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    }
    matched.sort_by_key(|d| d.span.start);
    matched
}

fn directives(
    root: tree_sitter::Node<'_>,
    text: &str,
    role: &dyn Fn(&str) -> Option<super::lang::Role>,
) -> Vec<Directive> {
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
) -> Option<Directive> {
    let name = annotation.child_by_field_name("name")?;
    let action = match role(&normalize(text.get(name.byte_range())?))? {
        super::lang::Role::DiagnosticExpect if annotation.kind() == "annotation" => Action::Expect,
        super::lang::Role::LintAllow => Action::SetLevel(Level::Allow),
        super::lang::Role::LintWarn => Action::SetLevel(Level::Warn),
        super::lang::Role::LintDeny => Action::SetLevel(Level::Deny),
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
    let value = first.child_by_field_name("value")?;
    let code = Code::parse(&normalize(text.get(value.byte_range())?))
        .filter(|code| action == Action::Expect || code.level().is_lint())?;
    Some(Directive {
        attribute: annotation.byte_range(),
        covers: covered(annotation, text.len())?,
        code,
        action,
    })
}

/// The source an annotation applies to: the whole module for `#![...]`, the next statement for
/// an annotation inside a block or lambda body, and otherwise the annotated node.
fn covered(annotation: tree_sitter::Node<'_>, length: usize) -> Option<Range<usize>> {
    if annotation.kind() == "inner_annotation" {
        return Some(0..length);
    }
    let parent = annotation.parent()?;
    if !matches!(parent.kind(), "block" | "lambda_expression" | "defer_block") {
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
            fn sample() -> Int {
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
            fn first() -> Int { missing }

            #[lint::deny(nv::semantic::no_such_lint)]
            fn second() -> Int { 2 }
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
    fn diagnostic_references_resolve_errors_and_reject_unknown_codes() {
        let source = indoc! {r#"
            #[diagnostic::expect(nv::semantic::unknown_name)]
            fn first() -> Int { missing }

            #[diagnostic::expect(nv::semantic::imaginary)]
            fn second() -> Int { 42 }
        "#};
        let analyzed = Analyzed::source(source);
        let diagnostics = analyzed.diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, Code::AnnotationInvalidReference);
        let (file, symbol) = analyzed
            .analysis()
            .symbol_at(crate::FileId::new(0), source.find("unknown_name").unwrap())
            .unwrap();
        assert_eq!(file, analyzed.file("lang/diagnostics/semantic.nv"));
        assert_eq!(symbol.kind, SymbolKind::Diagnostic);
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
