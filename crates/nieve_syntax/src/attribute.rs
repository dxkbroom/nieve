use std::ops::Range;

use tree_sitter::Node;

use crate::{Completion, CompletionEdit, KeywordDocumentation, SymbolKind, documentation};

/// Compiler-known control-flow contract attributes.
pub const CONTRACT_ATTRIBUTES: &[&str] = &["contract::calls_in_place", "contract::implies"];

pub(super) fn documentation(
    root: Node<'_>,
    source: &str,
    offset: usize,
) -> Option<KeywordDocumentation> {
    let token = root.descendant_for_byte_range(offset, offset.checked_add(1)?)?;
    let path = if token.kind() == "module_path" {
        token
    } else {
        token.parent()?
    };
    let annotation = path.parent().filter(|node| node.kind() == "annotation")?;
    if annotation.child_by_field_name("name")? != path {
        return None;
    }
    let name = source.get(path.byte_range())?;
    if !CONTRACT_ATTRIBUTES.contains(&name.strip_prefix("nv::").unwrap_or(name)) {
        return None;
    }
    Some(KeywordDocumentation {
        topic: documentation::find("nv::syntax::function")?,
        span: path.byte_range(),
    })
}

fn path_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | ':')
}

pub fn name_edit<'tree, 'a>(
    root: Node<'tree>,
    source: &'a str,
    offset: usize,
    token: &str,
) -> Option<(Node<'tree>, Range<usize>, &'a str)> {
    let before = source.get(..offset)?;
    let start = before.trim_end_matches(path_char).len();
    let opener_end = before[..start].trim_end().len();
    let opener =
        root.descendant_for_byte_range(opener_end.checked_sub(token.len())?, opener_end)?;
    // The token is available even when recovery puts the attribute in an ERROR node.
    if opener.kind() != token || opener.end_byte() != opener_end {
        return None;
    }
    let end = source.len() - source[offset..].trim_start_matches(path_char).len();
    Some((opener, start..end, &before[start..]))
}

pub fn complete<'a>(
    root: Node<'_>,
    source: &str,
    offset: usize,
    declared: impl FnOnce(&str, Range<usize>, Option<Node<'_>>) -> Vec<Completion<'a>>,
) -> Option<Vec<Completion<'a>>> {
    let (opener, range, prefix) = name_edit(root, source, offset, "#[")?;
    let target = opener
        .parent()
        .filter(|node| node.kind() == "annotation")
        .and_then(|node| node.parent());
    let mut names: Vec<&str> = Vec::new();
    if !prefix.is_empty()
        && target.is_none_or(|node| {
            matches!(
                node.kind(),
                "function_declaration"
                    | "operation_function"
                    | "initializer_declaration"
                    | "type_name"
            )
        })
    {
        names.extend(CONTRACT_ATTRIBUTES);
    }
    let mut items = declared(prefix, range.clone(), target);
    items.extend(
        names
            .into_iter()
            .filter(|name| name.starts_with(prefix))
            .map(|name| {
                let (signature, arguments) = if name == "contract::calls_in_place" {
                    (
                        format!("{name}(action, count: .ExactlyOnce)"),
                        "$1, count: .ExactlyOnce",
                    )
                } else if name == "contract::implies" {
                    (
                        format!("{name}(when: returned(true), condition: is<Type>(value))"),
                        "when: returned(true), condition: is<$1>(value)",
                    )
                } else {
                    (format!("{name}(\"name\")"), "\"$1\"")
                };
                call_completion(name, signature, arguments, source, range.clone())
            }),
    );
    Some(items)
}

pub fn call_completion<'a>(
    name: impl Into<std::borrow::Cow<'a, str>>,
    signature: impl Into<std::borrow::Cow<'a, str>>,
    arguments: &str,
    source: &str,
    range: Range<usize>,
) -> Completion<'a> {
    let name = name.into();
    let after_name = source[range.end..].trim_start();
    let (replacement, snippet) = if after_name.starts_with('(') {
        (name.to_string(), None)
    } else {
        let close = if after_name.starts_with(']') { "" } else { "]" };
        (
            format!("{name}({}){close}", without_tabstops(arguments)),
            Some(format!("{name}({arguments}){close}$0")),
        )
    };
    Completion {
        name,
        signature: signature.into(),
        kind: SymbolKind::Function,
        edit: Some(CompletionEdit {
            range,
            replacement,
            snippet,
        }),
    }
}

fn without_tabstops(snippet: &str) -> String {
    let mut text = String::new();
    let mut characters = snippet.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '$' && characters.peek().is_some_and(char::is_ascii_digit) {
            while characters.next_if(char::is_ascii_digit).is_some() {}
        } else {
            text.push(character);
        }
    }
    text
}

pub(super) fn missing_part(node: Node<'_>) -> Option<(usize, &'static str)> {
    let expected_name = "expected an attribute name after `#[`";
    let expected_member = "expected an attribute name after `::`";
    let expected_argument = "expected an attribute argument";
    if matches!(node.kind(), "annotation" | "inner_annotation") {
        let close = node.child_by_field_name("close");
        let end = close.map_or(node.end_byte(), |bracket| bracket.start_byte());
        let Some(name) = node.child_by_field_name("name") else {
            let message = if node.kind() == "inner_annotation" {
                "expected an inner attribute name after `#![`"
            } else {
                expected_name
            };
            return (!node.has_error()).then_some((end, message));
        };
        if node.has_error() {
            let next = name.next_sibling()?;
            return (next.is_error() && next.child_count() == 1 && next.child(0)?.kind() == "::")
                .then_some((next.end_byte(), expected_member));
        }
        return close
            .is_none()
            .then_some((end, "expected `]` to close the attribute"));
    }
    if !node.is_error() {
        return None;
    }
    let opener = node.child(0)?;
    if opener.kind() == "annotation" {
        return missing_part(opener).or_else(|| {
            (!opener.has_error()).then_some((
                opener.end_byte(),
                "expected a declaration after the attribute",
            ))
        });
    }
    if opener.kind() != "#[" {
        return None;
    }
    let part = opener
        .next_sibling()
        .filter(|child| child.start_position().row == opener.end_position().row);
    let Some(name) = part.filter(|child| matches!(child.kind(), "identifier" | "module_path"))
    else {
        return Some((opener.end_byte(), expected_name));
    };
    let next = name.next_sibling();
    Some(match next.map(|child| child.kind()) {
        Some("::") => (next?.end_byte(), expected_member),
        Some("(") => {
            let open = next?;
            match open
                .next_sibling()
                .filter(|child| matches!(child.kind(), "string" | "markdown_literal"))
            {
                Some(argument)
                    if argument
                        .next_sibling()
                        .is_some_and(|child| child.kind() == ")") =>
                {
                    (
                        argument.next_sibling()?.end_byte(),
                        "expected `]` to close the attribute",
                    )
                }
                Some(argument) => (
                    argument.end_byte(),
                    "expected `)` to close the attribute arguments",
                ),
                None => (open.end_byte(), expected_argument),
            }
        }
        _ => (name.end_byte(), "expected `]` to close the attribute"),
    })
}
