use tree_sitter::Node;

use super::{attribute, project};
use crate::Diagnostic;

pub(super) fn collect_diagnostics(root: Node<'_>, diagnostics: &mut Vec<Diagnostic>) {
    collect_errors(root, diagnostics);
    let mut cursor = root.walk();
    for import in root
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "module_import")
    {
        if import.has_error() || import.child_by_field_name("alias").is_some() {
            continue;
        }
        let (container, message) = match import.child_by_field_name("selector") {
            None => (import, "expected `members: [name]` after the comma"),
            Some(selector) if selector.child_by_field_name("member").is_none() => (
                selector,
                if selector
                    .child_by_field_name("category")
                    .is_some_and(|node| node.kind() == "types")
                {
                    "expected at least one type name inside `types: []`"
                } else {
                    "expected at least one member name inside `members: []`"
                },
            ),
            Some(_) => continue,
        };
        if let Some(close) = container.child_by_field_name("close") {
            let offset = close.start_byte();
            diagnostics.push(Diagnostic {
                code: "nv::syntax::missing_token",
                message: message.to_owned(),
                span: offset..offset,
            });
        }
    }
    diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
}

fn missing_token_message(node: Node<'_>) -> String {
    if node.kind() == "identifier"
        && let Some(parent) = node.parent()
        && parent.kind() == "type_name"
    {
        if under_field(parent, "return_type") {
            return "expected a return type".into();
        }
        if under_field(parent, "error_type") {
            return "expected an error type".into();
        }
        if under_field(parent, "type") {
            return "expected a type".into();
        }
    }
    format!("expected `{}`", node.kind())
}

fn under_field(node: Node<'_>, field: &str) -> bool {
    let mut current = node;
    while let Some(parent) = current.parent() {
        if parent
            .child_by_field_name(field)
            .is_some_and(|child| child.id() == current.id() || contains(child, current))
        {
            return true;
        }
        current = parent;
    }
    false
}

fn contains(parent: Node<'_>, child: Node<'_>) -> bool {
    let range = parent.byte_range();
    let child = child.byte_range();
    range.start <= child.start && child.end <= range.end
}

fn missing_recovered_part(node: Node<'_>) -> Option<(usize, &'static str)> {
    if let Some(keyword) = node.child_by_field_name("effects_keyword")
        && node.child_by_field_name("effects").is_none()
    {
        return Some((keyword.end_byte(), "expected an effect after `effects`"));
    }
    if node.kind() == "pattern_arguments"
        && let Some(comma) = node.child_by_field_name("missing_first")
    {
        return Some((comma.start_byte(), "expected a pattern before the comma"));
    }
    let message = match node.kind() {
        "let_statement" if node.child_by_field_name("incomplete_type").is_some() => {
            "expected `)` to close the function type parameters"
        }
        "match_arm" if node.child_by_field_name("arrow").is_none() => {
            "expected `->` after the pattern"
        }
        "match_arm" if node.child_by_field_name("value").is_none() => {
            "expected a match arm expression"
        }
        "constructor_pattern" if node.child_by_field_name("name").is_none() => {
            "expected a variant name"
        }
        "incomplete_effect_projection" => "expected an associated effect name",
        "pattern_path" if node.child_by_field_name("member").is_none() => "expected a path member",
        "pattern_arguments" if node.child_by_field_name("close").is_none() => "expected `)`",
        _ => return None,
    };
    Some((node.end_byte(), message))
}

fn collect_errors(node: Node<'_>, diagnostics: &mut Vec<Diagnostic>) {
    if let Some((offset, message)) =
        attribute::missing_part(node).or_else(|| project::missing_part(node))
    {
        diagnostics.push(Diagnostic {
            code: "nv::syntax::missing_token",
            message: message.to_owned(),
            span: offset..offset,
        });
    } else if node.is_missing() {
        diagnostics.push(Diagnostic {
            code: "nv::syntax::missing_token",
            message: missing_token_message(node),
            span: node.byte_range(),
        });
    } else if node.is_error() {
        diagnostics.push(Diagnostic {
            code: "nv::syntax::unexpected_input",
            message: "unexpected input".to_owned(),
            span: node.byte_range(),
        });
    } else if node.kind() == "identifier"
        && let Some(keyword) = node.child(0)
    {
        // Contextual annotation labels are valid even when the parser wraps the keyword.
        if matches!(keyword.kind(), "when" | "as")
            && let Some(parent) = node.parent()
            && parent.kind() == "annotation_argument"
            && parent.child_by_field_name("label") == Some(node)
        {
            return;
        }
        // Ordinary identifiers are leaves. A recovered reserved word wraps its token.
        diagnostics.push(Diagnostic {
            code: "nv::syntax::reserved_keyword",
            message: format!(
                "`{}` is reserved and cannot be used as an identifier",
                keyword.kind()
            ),
            span: node.byte_range(),
        });
    } else if node.child_count() != 0 {
        // The grammar also produces nodes for some incomplete constructs.
        let start = diagnostics.len();
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_errors(child, diagnostics);
        }
        if node.kind() == "let_statement"
            && node.child_by_field_name("else").is_some()
            && let Some(lambda) = node
                .child_by_field_name("value")
                .and_then(|value| value.child_by_field_name("trailing_lambda"))
        {
            diagnostics.push(Diagnostic {
                code: "nv::syntax::unexpected_input",
                message: "put the lambda inside the call's parentheses before `else`".into(),
                span: lambda.byte_range(),
            });
        }
        if diagnostics.len() == start
            && let Some((offset, message)) = missing_recovered_part(node)
        {
            diagnostics.push(Diagnostic {
                code: "nv::syntax::missing_token",
                message: message.to_owned(),
                span: offset..offset,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parse;
    use indoc::{formatdoc, indoc};

    #[test]
    fn reports_incomplete_imports_without_swallowing_the_next_function() {
        for (suffix, closing, message) in [
            (" )]", ')', "expected `members: [name]` after the comma"),
            (
                " members: [])]",
                ']',
                "expected at least one member name inside `members: []`",
            ),
        ] {
            let header = format!("#![scope::import(network::ports,{suffix}");
            let source = formatdoc! {r#"
                {header}

                function listener_port() -> Int {{ https_port() }}"#};
            let parsed = parse(&source).unwrap();
            assert_eq!(parsed.ast(&source).functions.len(), 1);
            let diagnostics = parsed.syntax_diagnostics();
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            let diagnostic = &diagnostics[0];
            assert_eq!(diagnostic.code, "nv::syntax::missing_token");
            assert_eq!(diagnostic.message, message);
            let offset = header.find(closing).unwrap();
            assert_eq!(diagnostic.span, offset..offset);
        }
    }

    #[test]
    fn recovered_enum_payload_keeps_the_next_function() {
        let source = indoc! {"
            enum Slot {
                Filled(),
            }

            function favorite() -> Int { 1 }
        "};
        let parsed = parse(source).unwrap();
        let ast = parsed.ast(source);
        assert_eq!(ast.enums.len(), 1);
        assert_eq!(ast.functions.len(), 1);
        let diagnostics = parsed.syntax_diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "nv::syntax::missing_token");
        assert_eq!(diagnostics[0].message, "expected `identifier`");
    }

    #[test]
    fn missing_return_type_names_the_slot() {
        let source = indoc! {"
            function fail() -> {
            }
        "};
        let parsed = parse(source).unwrap();
        let diagnostics = parsed.syntax_diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "nv::syntax::missing_token");
        assert_eq!(diagnostics[0].message, "expected a return type");
    }

    #[test]
    fn unexpected_token_in_an_enum_does_not_swallow_the_next_function() {
        let source = indoc! {"
            enum Color { 1, Red }

            function favorite() -> Int { 1 }
        "};
        let parsed = parse(source).unwrap();
        let ast = parsed.ast(source);
        assert_eq!(ast.enums.len(), 1);
        assert_eq!(ast.enums[0].variants.len(), 1);
        assert_eq!(ast.functions.len(), 1);
        let diagnostics = parsed.syntax_diagnostics();
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "nv::syntax::unexpected_input"),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn recovers_an_incomplete_function_type_without_swallowing_the_next_function() {
        let source = indoc! {r#"
            function apply() -> Int {
                let action: function(_ id: Int
                1
            }

            function next() -> Int { 2 }
        "#};
        let parsed = parse(source).unwrap();
        assert_eq!(parsed.ast(source).functions.len(), 2);
        assert!(
            parsed
                .syntax_diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code.starts_with("nv::syntax::")),
            "{:?}",
            parsed.syntax_diagnostics()
        );
    }
}
