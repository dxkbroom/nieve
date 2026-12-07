use tree_sitter::Node;

use super::attribute;
use crate::Diagnostic;

pub(super) fn collect_diagnostics(root: Node<'_>, diagnostics: &mut Vec<Diagnostic>) {
    collect_errors(root, diagnostics);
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
    if let Some((offset, message)) = attribute::missing_part(node) {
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
            && (parent.kind() == "argument" && parent.child_by_field_name("label") == Some(node)
                || parent.kind() == "parameter"
                    && parent.child_by_field_name("external_label") == Some(node))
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
    fn keeps_incomplete_import_arguments_and_the_following_function() {
        for suffix in [" )]", " members: [])]"] {
            let header = format!("#![scope::import(network::ports,{suffix}");
            let source = formatdoc! {r#"
                {header}

                function listener_port() -> Int {{ https_port() }}"#};
            let parsed = parse(&source).unwrap();
            assert_eq!(parsed.ast(&source).functions.len(), 1);
            assert!(parsed.syntax_diagnostics().is_empty());
            assert_eq!(parsed.ast(&source).inner_annotations.len(), 1);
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
